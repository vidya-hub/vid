/* The C side of vidpdf. MuPDF reports errors with longjmp, which must not cross
 * Rust code, so every call is wrapped here and returns a status instead. */

#include <mupdf/fitz.h>
#include <pthread.h>

typedef struct {
    fz_context *ctx;
    fz_document *doc;
    float width, height;
    int reflowable;
    /* How much larger fixed pages are, and which part of them is shown. */
    float zoom, left, top;
    char error[256];
} vp_book;

/* The image decoder and text shaper keep process-wide settings, so books open at
 * the same time must share one set of locks. */
static pthread_mutex_t mutexes[FZ_LOCK_MAX];
static pthread_once_t mutexes_ready = PTHREAD_ONCE_INIT;

static void make_mutexes(void)
{
    for (int i = 0; i < FZ_LOCK_MAX; i++)
        pthread_mutex_init(&mutexes[i], NULL);
}

static void lock(void *user, int which) { (void)user; pthread_mutex_lock(&mutexes[which]); }
static void unlock(void *user, int which) { (void)user; pthread_mutex_unlock(&mutexes[which]); }

/* Remembers the caught error; always returns -1. */
static int failed(vp_book *book)
{
    int code;
    fz_strlcpy(book->error, fz_convert_error(book->ctx, &code), sizeof book->error);
    return -1;
}

const char *vp_error(vp_book *book) { return book->error; }

void vp_close(vp_book *book)
{
    if (!book)
        return;
    if (book->ctx) {
        fz_drop_document(book->ctx, book->doc);
        fz_drop_context(book->ctx);
    }
    free(book);
}

vp_book *vp_new(size_t cache_bytes)
{
    vp_book *book = calloc(1, sizeof *book);
    if (!book)
        return NULL;
    book->zoom = 1;
    pthread_once(&mutexes_ready, make_mutexes);
    fz_locks_context locks = { NULL, lock, unlock };
    book->ctx = fz_new_context(NULL, &locks, cache_bytes);
    if (!book->ctx) {
        free(book);
        return NULL;
    }
    return book;
}

/* The engine leaves out the last byte of a Markdown file, which it takes for the
 * end of a string. So it gets one byte more. */
static fz_document *open_markdown(fz_context *ctx, const char *path, const char *index)
{
    fz_document *doc = NULL;
    fz_buffer *text = NULL;
    fz_stream *stream = NULL, *accel = NULL;
    fz_archive *dir = NULL;
    char folder[4096];

    fz_var(doc);
    fz_var(text);
    fz_var(stream);
    fz_var(accel);
    fz_var(dir);
    fz_try(ctx) {
        text = fz_read_file(ctx, path);
        fz_append_byte(ctx, text, '\n');
        stream = fz_open_buffer(ctx, text);
        if (index)
            accel = fz_open_file(ctx, index);
        fz_dirname(folder, path, sizeof folder);
        dir = fz_open_directory(ctx, folder);
        doc = fz_open_accelerated_document_with_stream_and_dir(ctx, path, stream, accel, dir);
    }
    fz_always(ctx) {
        fz_drop_archive(ctx, dir);
        fz_drop_stream(ctx, accel);
        fz_drop_stream(ctx, stream);
        fz_drop_buffer(ctx, text);
    }
    fz_catch(ctx)
        fz_rethrow(ctx);
    return doc;
}

int vp_open(vp_book *book, const char *path, const char *index, float width, float height)
{
    fz_context *ctx = book->ctx;
    fz_try(ctx) {
        fz_register_document_handlers(ctx);
        const char *end = strrchr(path, '.');
        if (end && !fz_strcasecmp(end, ".md"))
            book->doc = open_markdown(ctx, path, index);
        else
            book->doc = fz_open_accelerated_document(ctx, path, index);
        if (fz_needs_password(ctx, book->doc))
            fz_throw(ctx, FZ_ERROR_ARGUMENT, "this book is password protected");
        book->reflowable = fz_is_document_reflowable(ctx, book->doc);
        book->width = width;
        book->height = height;
    }
    fz_catch(ctx)
        return failed(book);
    return 0;
}

fz_buffer *vid_html_source(fz_context *ctx, fz_document *doc);

/* The HTML that an HTML, Markdown or text file has become. It stays until the
 * book is closed or opened in parts. NULL for other books. */
const unsigned char *vp_html(vp_book *book, size_t *size)
{
    unsigned char *html = NULL;
    fz_buffer *source = vid_html_source(book->ctx, book->doc);
    *size = source ? fz_buffer_storage(book->ctx, source, &html) : 0;
    return html;
}

/* Opens an EPUB whose files are in memory, in place of any file that is open.
 * Pictures come from `folder`. */
int vp_open_parts(vp_book *book, const char *folder, const char *const *names, const unsigned char *const *data,
                  const size_t *sizes, int count, const char *index, float width, float height)
{
    fz_context *ctx = book->ctx;
    fz_archive *tree = NULL, *dir = NULL, *both = NULL;
    fz_stream *accel = NULL;
    fz_var(tree);
    fz_var(dir);
    fz_var(both);
    fz_var(accel);
    fz_try(ctx) {
        fz_register_document_handlers(ctx);
        tree = fz_new_tree_archive(ctx, NULL);
        for (int i = 0; i < count; i++)
            fz_tree_archive_add_data(ctx, tree, names[i], data[i], sizes[i]);
        dir = fz_open_directory(ctx, folder);
        both = fz_new_multi_archive(ctx);
        fz_mount_multi_archive(ctx, both, dir, NULL);
        /* The last one is looked at first. */
        fz_mount_multi_archive(ctx, both, tree, NULL);
        if (index)
            accel = fz_open_file(ctx, index);
        fz_document *parts = fz_open_accelerated_document_with_stream_and_dir(ctx, "vid.epub", NULL, accel, both);
        fz_drop_document(ctx, book->doc);
        book->doc = parts;
        book->reflowable = 1;
        book->width = width;
        book->height = height;
    }
    fz_always(ctx) {
        fz_drop_stream(ctx, accel);
        fz_drop_archive(ctx, both);
        fz_drop_archive(ctx, dir);
        fz_drop_archive(ctx, tree);
    }
    fz_catch(ctx)
        return failed(book);
    return 0;
}

/* Sets the text style. Without css only the size changes, and the chapters need
 * not be read again. Costs nothing for books with fixed pages. */
int vp_style(vp_book *book, const char *css, int publisher_css, float em)
{
    fz_context *ctx = book->ctx;
    fz_try(ctx) {
        if (book->reflowable) {
            if (css)
                fz_style_document(ctx, book->doc, publisher_css, css);
            fz_layout_document(ctx, book->doc, book->width, book->height, em);
            /* The engine applies both at the next question about pages; our own
             * way to the words does not count as one. */
            fz_count_chapters(ctx, book->doc);
        }
    }
    fz_catch(ctx)
        return failed(book);
    return 0;
}

int vp_chapters(vp_book *book)
{
    int count = 0;
    fz_var(count);
    fz_try(book->ctx)
        count = fz_count_chapters(book->ctx, book->doc);
    fz_catch(book->ctx)
        return failed(book);
    return count;
}

int vp_chapter_pages(vp_book *book, int chapter)
{
    int count = 0;
    fz_var(count);
    fz_try(book->ctx)
        count = fz_count_chapter_pages(book->ctx, book->doc, chapter);
    fz_catch(book->ctx)
        return failed(book);
    return count;
}

/* Fits and centres a fixed page on the screen. */
static fz_matrix placing(vp_book *book, fz_rect area)
{
    fz_matrix place = fz_identity;
    if (!book->reflowable && !fz_is_empty_rect(area)) {
        float w = area.x1 - area.x0, h = area.y1 - area.y0;
        float scale = fz_min(book->width / w, book->height / h);
        place = fz_pre_translate(fz_scale(scale, scale), -area.x0, -area.y0);
        place.e += (book->width - w * scale) / 2;
        place.f += (book->height - h * scale) / 2;
        /* The reader has gone closer, and looks at a part of the page. */
        place = fz_concat(place, fz_scale(book->zoom, book->zoom));
        place.e -= book->left;
        place.f -= book->top;
    }
    return place;
}

/* Draws a page into width * height grey bytes, fitted and centred. */
int vp_draw(vp_book *book, int chapter, int number, unsigned char *grey)
{
    fz_context *ctx = book->ctx;
    int width = (int)book->width, height = (int)book->height;
    fz_page *page = NULL;
    fz_pixmap *pixels = NULL;
    fz_device *device = NULL;
    fz_var(page);
    fz_var(pixels);
    fz_var(device);
    memset(grey, 255, (size_t)width * height);
    fz_try(ctx) {
        page = fz_load_chapter_page(ctx, book->doc, chapter, number);
        fz_rect area = fz_bound_page(ctx, page);
        fz_matrix place = placing(book, area);
        pixels = fz_new_pixmap_with_data(ctx, fz_device_gray(ctx), width, height, NULL, 0, width, grey);
        device = fz_new_draw_device(ctx, place, pixels);
        fz_run_page(ctx, page, device, fz_identity, NULL);
        fz_close_device(ctx, device);
    }
    fz_always(ctx) {
        fz_drop_device(ctx, device);
        fz_drop_pixmap(ctx, pixels);
        fz_drop_page(ctx, page);
    }
    fz_catch(ctx)
        return failed(book);
    return 0;
}

/* Copies "info:Title" or "info:Author"; empty if the book does not say. */
int vp_detail(vp_book *book, const char *key, char *text, int size)
{
    text[0] = 0;
    fz_try(book->ctx)
        fz_lookup_metadata(book->ctx, book->doc, key, text, size);
    fz_catch(book->ctx)
        return failed(book);
    return 0;
}

typedef void (*vp_entry)(void *list, int depth, const char *title, const char *link, int chapter, int page);

static void add_entries(vp_book *book, fz_outline *entry, int depth, vp_entry add, void *list)
{
    fz_context *ctx = book->ctx;
    for (; entry && depth < 32; entry = entry->next) {
        fz_location spot = entry->page;
        if (spot.page < 0 && entry->uri) {
            /* Without its #fragment, a link is found without laying the chapter out. */
            char file[1024];
            fz_strlcpy(file, entry->uri, sizeof file);
            file[strcspn(file, "#")] = 0;
            spot = fz_resolve_link(ctx, book->doc, file, NULL, NULL);
        }
        add(list, depth, entry->title ? entry->title : "", entry->uri ? entry->uri : "", spot.chapter, spot.page);
        add_entries(book, entry->down, depth + 1, add, list);
    }
}

/* Calls add for every entry in the table of contents. */
int vp_contents(vp_book *book, vp_entry add, void *list)
{
    fz_context *ctx = book->ctx;
    fz_outline *outline = NULL;
    fz_var(outline);
    fz_try(ctx) {
        outline = fz_load_outline(ctx, book->doc);
        add_entries(book, outline, 0, add, list);
    }
    fz_always(ctx)
        fz_drop_outline(ctx, outline);
    fz_catch(ctx)
        return failed(book);
    return 0;
}

/* The page a link leads to, laying its chapter out if needed, and how far down on
 * the screen: 0 if only the page is known. For text that is without its margin. */
int vp_link(vp_book *book, const char *uri, int *chapter, int *number, float *y)
{
    fz_context *ctx = book->ctx;
    fz_page *page = NULL;
    fz_var(page);
    fz_try(ctx) {
        fz_link_dest dest = fz_resolve_link_dest(ctx, book->doc, uri);
        *chapter = dest.loc.chapter;
        *number = dest.loc.page;
        int down = dest.type == FZ_LINK_DEST_XYZ || dest.type == FZ_LINK_DEST_FIT_H || dest.type == FZ_LINK_DEST_FIT_BH;
        *y = down && dest.y > 0 ? dest.y : 0;
        if (*y > 0 && dest.loc.page >= 0 && !book->reflowable) {
            page = fz_load_chapter_page(ctx, book->doc, dest.loc.chapter, dest.loc.page);
            *y = fz_transform_point_xy(0, dest.y, placing(book, fz_bound_page(ctx, page))).y;
        }
    }
    fz_always(ctx)
        fz_drop_page(ctx, page);
    fz_catch(ctx)
        return failed(book);
    return 0;
}

typedef void (*vp_link_found)(void *list, const char *uri, int outside, float x, float y, float w, float h);

/* Calls add for every link on a page. One that goes over two lines comes twice. */
int vp_links(vp_book *book, int chapter, int number, vp_link_found add, void *list)
{
    fz_context *ctx = book->ctx;
    fz_page *page = NULL;
    fz_link *links = NULL;
    fz_var(page);
    fz_var(links);
    fz_try(ctx) {
        page = fz_load_chapter_page(ctx, book->doc, chapter, number);
        links = fz_load_links(ctx, page);
        fz_matrix place = placing(book, fz_bound_page(ctx, page));
        for (fz_link *link = links; link; link = link->next) {
            fz_rect area = fz_transform_rect(link->rect, place);
            if (link->uri && *link->uri)
                add(list, link->uri, fz_is_external_link(ctx, link->uri), area.x0, area.y0, area.x1 - area.x0,
                    area.y1 - area.y0);
        }
    }
    fz_always(ctx) {
        fz_drop_link(ctx, links);
        fz_drop_page(ctx, page);
    }
    fz_catch(ctx)
        return failed(book);
    return 0;
}

/* From our patch vid-places.patch. */
typedef struct fz_html_s fz_html;
typedef void (vid_word_fn)(void *user, const char *text, int page, float x, float y, float w, float h);
void vid_walk_html(fz_html *html, vid_word_fn *word, void *user);
fz_html *vid_epub_chapter(fz_context *ctx, fz_document *doc, int chapter);
fz_html *vid_epub_text(fz_context *ctx, fz_document *doc, int chapter);
fz_html *vid_html_text(fz_context *ctx, fz_document *doc);
void fz_drop_html(fz_context *ctx, fz_html *html);

/* Letters are counted from the start of the chapter, or of a fixed page. The
 * count does not depend on the text size, so it can mark a place for good. */
typedef void (*vp_word)(void *list, const char *text, int joined, int letter, int page, float x, float y, float w,
                        float h);

typedef struct {
    vp_word add;
    void *list;
    int wanted, letter, joined;
} vp_words_state;

static void count_word(void *user, const char *text, int page, float x, float y, float w, float h)
{
    vp_words_state *state = user;
    if (!text) {
        state->joined = 0;
        return;
    }
    if (!strcmp(text, "\xc2\xa0")) { /* a space that may not break a line */
        state->letter++;
        state->joined = 0;
        return;
    }
    if (state->wanted < 0 || page == state->wanted)
        state->add(state->list, text, state->joined, state->letter, page, x, y, w, h);
    state->letter += *text ? fz_utflen(text) : 1;
    state->joined = 1;
}

static void fixed_words(vp_book *book, int chapter, int number, vp_words_state *state)
{
    fz_context *ctx = book->ctx;
    fz_page *page = NULL;
    fz_stext_page *text = NULL;
    fz_var(page);
    fz_var(text);
    fz_try(ctx) {
        page = fz_load_chapter_page(ctx, book->doc, chapter, number);
        fz_matrix place = placing(book, fz_bound_page(ctx, page));
        text = fz_new_stext_page_from_page(ctx, page, NULL);
        for (fz_stext_block *block = text->first_block; block; block = block->next) {
            if (block->type != FZ_STEXT_BLOCK_TEXT)
                continue;
            for (fz_stext_line *line = block->u.t.first_line; line; line = line->next) {
                char word[256];
                int length = 0;
                fz_rect area = fz_empty_rect;
                for (fz_stext_char *ch = line->first_char;; ch = ch->next) {
                    int gap = !ch || ch->c <= 32 || ch->c == 160;
                    if (length && (gap || length > 240)) {
                        word[length] = 0;
                        area = fz_transform_rect(area, place);
                        count_word(state, word, number, area.x0, area.y0, area.x1 - area.x0, area.y1 - area.y0);
                        length = 0;
                        area = fz_empty_rect;
                    }
                    if (gap)
                        count_word(state, NULL, 0, 0, 0, 0, 0);
                    if (!ch)
                        break;
                    if (!gap) {
                        length += fz_runetochar(word + length, ch->c);
                        area = fz_union_rect(area, fz_rect_from_quad(ch->quad));
                    }
                }
            }
        }
    }
    fz_always(ctx) {
        fz_drop_stext_page(ctx, text);
        fz_drop_page(ctx, page);
    }
    fz_catch(ctx)
        fz_rethrow(ctx);
}

/* Calls add for every word on a page, or in the whole chapter if page is -1.
 * Images come as empty text. Fixed books always need a page. With -2 the words of the
 * whole chapter come without their pages and areas, which takes far less time. */
int vp_words(vp_book *book, int chapter, int page, vp_word add, void *list)
{
    fz_context *ctx = book->ctx;
    fz_html *html = NULL;
    vp_words_state state = { add, list, page, 0, 0 };
    fz_var(html);
    fz_try(ctx) {
        html = page == -2 ? vid_epub_text(ctx, book->doc, chapter) : vid_epub_chapter(ctx, book->doc, chapter);
        if (!html)
            html = vid_html_text(ctx, book->doc);
        if (html)
            vid_walk_html(html, count_word, &state);
        else
            fixed_words(book, chapter, page, &state);
    }
    fz_always(ctx)
        fz_drop_html(ctx, html);
    fz_catch(ctx)
        return failed(book);
    return 0;
}

/* Fixed pages are drawn this much larger from now on, from this point of the
 * larger page. */
void vp_view(vp_book *book, float zoom, float left, float top)
{
    book->zoom = zoom;
    book->left = left;
    book->top = top;
}

int vp_reflowable(vp_book *book) { return book->reflowable; }

/* Saves the page counts found so far, so the next opening can skip that work. */
int vp_save_index(vp_book *book, const char *path)
{
    fz_context *ctx = book->ctx;
    fz_try(ctx) {
        if (fz_document_supports_accelerator(ctx, book->doc))
            fz_save_accelerator(ctx, book->doc, path);
    }
    fz_catch(ctx)
        return failed(book);
    return 0;
}
