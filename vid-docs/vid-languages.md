# Languages of India

Books, articles, titles and lists work in these languages, and names can be searched for. Checked on the Mac with one test page for each (December 2026), but not yet by a reader of each language.

| Letters | Languages checked |
|---|---|
| Devanagari | Hindi, Marathi, Sanskrit, Nepali |
| Bengali | Bengali, Assamese |
| Tamil, Telugu, Kannada, Malayalam, Gujarati, Odia | The languages of these names |
| Gurmukhi | Punjabi |
| Arabic letters | Urdu, Sindhi, Kashmiri |
| Meetei Mayek, Ol Chiki | Manipuri, Santali |

Others in the same letters, such as Konkani, Maithili, Dogri and Bodo, use the same fonts, but were not tried.

## In books

The engine has the fonts already, one weight of each. These things were wrong and are changed in `vid-patches/vid-indian-letters.patch`:

- **Hyphens tore the letters apart** when a book named its language, or named English by mistake. Words in these letters are no longer split.
- **The gap after a full stop closed.** Drawing a page leaves its scale in the font, and a letter that was measured for the first time after that got no width. This could happen in any language; War and Peace and Kanyasulkam were not affected.
- **Bold** is made from the normal weight, for there is no bold one.
- **Urdu, Sindhi and Kashmiri** start on the right, even if the book does not say so.
- **Urdu** has its own sloping letters (Nastaliq) and more room between lines, if the book or the page names the language. If not, it is shown in the Arabic ones (Naskh).

The right edge is not straight in these languages: without hyphens the gaps between their long words would be too wide.

`vid-crates/vidpdf/tests/indian.rs` checks all of it. Each of its tests fails with the engine as it was.

## In titles and lists

`vid-gfx` has a font for each alphabet and reads it when the first letter needs it. Text that mixes both directions is put in order there (`Type::runs`).

## In the search

| Search | Languages |
|---|---|
| Names of books and articles, in the Library | All that can be typed |
| Inside one open book, with the glass in its menu | All that can be typed |
| Notes | All that can be typed |
| Inside all books | English only |

Inside all books only English is searched for, because every book has to be read once for that, which takes long on the Kindle (`words.rs`).

The keyboard has English letters only, so words are typed as they sound (`vid-crates/vid/src/search.rs`):

- **Telugu, Kannada, Malayalam:** as spoken; the typed text may be anywhere in a word.
- **Hindi, Marathi, Bengali, Gujarati, Punjabi, Odia:** the "a" is ignored after the first letter, because it is written where nobody says it. "sarkar" finds सरकार. The word has to start the same way.
- **Tamil:** k and g, t and d, p and b are the same, as one letter stands for both.

## Not done

- Urdu, Sindhi, Kashmiri, Manipuri and Santali cannot be typed, so their words cannot be searched for.
- In a book that is read from right to left, pages still turn as in English.
- Old PDF books that use their own numbering of letters look right, but cannot be searched.
