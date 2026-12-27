#!/bin/sh
# The pipeline on a server, from the Mac. See vid-docs/vid-updates.md.
#   vid-rollout.sh          gives this commit to it as main: test, build, and a new
#                           version is published for every Kindle
#   vid-rollout.sh --try    the same, but nothing is given out
#   vid-rollout.sh log      what it did the last time
#   vid-rollout.sh key      puts the key that signs updates there
#   vid-rollout.sh token    puts the GitHub token there: the one in the clipboard, or it asks
#   vid-rollout.sh setup    puts the pipeline there, or a newer one in its place
# Where that is stays in this copy of the repository only:
#   git config vid.machine user@address; git config vid.machine-key file
set -e
cd "$(dirname "$0")/.."
to=$(git config vid.machine) && with=$(git config vid.machine-key) || { sed -n '10,11p' "$0" >&2; exit 1; }
there() { ssh -i "$with" -o BatchMode=yes -o ConnectTimeout=15 "$to" "$@"; }
# Kept by root, for the one service that needs it.
secret() { there "sudo sh -c 'umask 077; cat > /etc/vid-pipeline/$1.new && test -s /etc/vid-pipeline/$1.new && mv -f /etc/vid-pipeline/$1.new /etc/vid-pipeline/$1'"; }
push() {
    [ -z "$(git status --porcelain)" ] || { echo "vid-rollout: commit the changes first" >&2; exit 1; }
    commit=$(git rev-parse HEAD)
    if there "git -C /srv/vid-pipeline/vid.git rev-parse -q --verify refs/heads/$1" | grep -q "$commit"; then
        # Pushing the same again would do nothing.
        there "cd /srv/vid-pipeline/vid.git && echo 0 $commit refs/heads/$1 | hooks/post-receive"
    else
        GIT_SSH_COMMAND="ssh -i '$with' -o BatchMode=yes" git push $2 "$to:/srv/vid-pipeline/vid.git" "HEAD:refs/heads/$1"
    fi
    there "! systemctl -q is-failed vid-pipeline-build.service && ! systemctl -q is-failed vid-pipeline-rollout.service"
}
case $1 in
'') push main ;;
--try) push vid-try/mac --force ;;
log) there "journalctl -q -o short -n 200 -t vid-build -t vid-rollout" ;;
key) secret update-key.pem < "${VID_UPDATE_KEY:-$HOME/.config/vid/vid-update-key.pem}"; echo "the key is there" ;;
token)
    # Never shown, never in a file here, and never part of a command, where others could see it.
    token=$(pbpaste 2> /dev/null | tr -d '[:space:]') || token=''
    copied=''
    case $token in
    github_pat_*) copied=1; echo "taking the token from the clipboard" ;;
    *)
        printf 'Paste the token and press Enter (it is not shown): '
        trap 'stty echo' EXIT; stty -echo; read -r token; stty echo; echo
        token=$(printf '%s' "$token" | tr -d '[:space:]') ;;
    esac
    case $token in github_pat_*) ;; *) echo "vid-rollout: that is no fine-grained token, they begin with github_pat_" >&2; exit 1 ;; esac
    page=$(sed -n 's|^pub const UPDATES: &str = "https://github.com/\(.*\)/releases";|\1|p' vid-crates/vid-kindle/src/lib.rs)
    ask() {
        printf 'header = "Authorization: Bearer %s"\n' "$token" |
            curl -sS -K - -o /dev/null -w '%{http_code}' "$@" "https://api.github.com/repos/$page"
    }
    code=$(ask)
    [ "$code" = 200 ] || { echo "vid-rollout: GitHub does not take this token for $page (it answered $code)" >&2; exit 1; }
    # A release without a name is never made, but only who may make one is told so (422).
    page=$page/releases code=$(ask -X POST -d '{}')
    [ "$code" = 422 ] || {
        echo "vid-rollout: this token may read ${page%/releases}, but not publish there (GitHub answered $code)." >&2
        echo "On GitHub, edit the token: Repository permissions, Contents, Read and write. Then run this again." >&2
        exit 1
    }
    printf '%s' "$token" | secret updates-token
    [ -z "$copied" ] || printf '' | pbcopy
    echo "the token is on the machine${copied:+, and the clipboard is empty again}" ;;
setup)
    T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
    cp vid-server/vid-pipeline-* "$T/"
    if ! there "test -d /opt/vid-pipeline/given/books"; then
        mkdir -p "$T/given/books"
        cp vid-downloads/mupdf-1.28.7-source.tar.gz "$T/given/"
        cp vid-testbooks/* "$T/given/books/"
    fi
    COPYFILE_DISABLE=1 tar --no-xattrs -cf - -C "$T" . |
        there 'new=$(mktemp -d) && tar -xf - -C "$new" && sudo sh "$new/vid-pipeline-install.sh"; how=$?; sudo rm -rf "$new"; exit $how' ;;
*) sed -n '2,11p' "$0" >&2; exit 2 ;;
esac
