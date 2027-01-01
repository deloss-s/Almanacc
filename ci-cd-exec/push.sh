#!/usr/bin/env bash
# Pushes everything of this project to both git servers: the code of main and the release v<version>
# with the installers.
#   ci-cd-exec/push.sh            the notes are the message of the commit that set the version
#   ci-cd-exec/push.sh "Notes"    other notes
# The installers are those from build.sh. If there are none, or the app has changed since, they are
# built first. If this version is on the servers already, only the code goes there; if the app has
# changed since, the version in src-tauri/tauri.conf.json must be raised first.
# Forgejo and installers/ keep only the newest release, GitHub keeps all. Tags stay everywhere.
#
# Needs gh signed in and the login git uses for Forgejo (the remotes origin-gh and origin).
set -euo pipefail
cd "$(dirname "$0")/.."
. ci-cd-exec/build.sh

[ $# -le 1 ] || fail 'Usage: ci-cd-exec/push.sh ["Notes"]'
[ "$(git branch --show-current)" = main ] || fail "Switch to main first"
[ -z "$(git status --porcelain)" ] || fail "Commit the changes first"
brew_tools jq jq gh gh
gh auth status >/dev/null 2>&1 || fail "Sign in to GitHub first: gh auth login"

tag="v$version"
files=()
for platform in $platforms; do files+=("$(installer "$platform")"); done
url=$(git remote get-url origin)
server=$(printf '%s' "$url" | sed -E 's#^https://([^/]+)/.*#\1#')
repo=$(printf '%s' "$url" | sed -E 's#^https://[^/]+/##; s#\.git$##')
gh_repo=$(git remote get-url origin-gh | sed -E 's#^https://github\.com/##; s#\.git$##')

# Forgejo's API. The login goes to curl on stdin, so that it is not in the process list.
api() {
  local method=$1 path=$2 creds user pass
  shift 2
  creds=$(printf 'protocol=https\nhost=%s\n\n' "$server" | git credential fill)
  user=$(printf '%s\n' "$creds" | sed -n 's/^username=//p')
  pass=$(printf '%s\n' "$creds" | sed -n 's/^password=//p')
  printf 'user = "%s:%s"\n' "$user" "$pass" |
    curl -sS --fail-with-body --connect-timeout 10 -K - -X "$method" "https://$server/api/v1/repos/$repo$path" "$@"
}
api GET "" >/dev/null || fail "Forgejo does not answer, or there is no login for $server in the keychain"

# The connection to GitHub drops now and then.
try() {
  local pause
  for pause in 2 4 8; do
    "$@" && return 0
    sleep "$pause"
  done
  "$@"
}

# Is anything in the app different between a commit and now?
changed() {
  ! git diff --quiet "$1" HEAD -- . "${not_in_app[@]}" ':!.gitignore' ':!.gitattributes' ':!.github' ':!.forgejo' ':!ci-cd-exec'
}

# The files of this release on a server.
on_forgejo() { api GET /releases?limit=50 | jq -r --arg t "$tag" '.[] | select(.tag_name == $t and (.draft | not)) | .assets[].name'; }
on_github() {
  gh api --paginate "repos/$gh_repo/releases?per_page=100" |
    jq -r --arg t "$tag" '.[] | select(.tag_name == $t and (.draft | not)) | .assets[].name'
}
missing() { # <names on the server>
  local file
  for file in "${files[@]}"; do
    printf '%s\n' "$1" | grep -Fx "$file" >/dev/null || echo "$file"
  done
}

git fetch -q --tags "$url"
if git rev-parse -q --verify "refs/tags/$tag" >/dev/null; then
  ! changed "$tag" || fail "The app has changed since $tag. Raise the version in $version_file and commit"
fi
names=$(try on_forgejo); forgejo_needs=$(missing "$names")
names=$(try on_github); github_needs=$(missing "$names")

if [ -n "$forgejo_needs$github_needs" ]; then
  for file in "${files[@]}"; do
    from=$(cat "$state/$file" 2>/dev/null || true)
    if [ ! -f "installers/$file" ] || ! git cat-file -e "$from^{commit}" 2>/dev/null || changed "$from"; then
      echo "$file is not there, or it is not from this version of the app: building"
      build
      [ -z "$(git status --porcelain)" ] || fail "The build has changed files of the repository: see git status"
      break
    fi
  done
fi

say "Pushing the code"
for remote in origin origin-gh; do
  git remote get-url "$remote" >/dev/null 2>&1 || continue
  git push "$remote" main
done
for remote in origin origin-gh; do
  url=$(git remote get-url "$remote" 2>/dev/null) || continue
  there=$(git ls-remote "$url" refs/heads/main | cut -f1)
  [ "$there" = "$(git rev-parse HEAD)" ] || fail "main on $remote is not the same as here"
  echo "$remote: $(git rev-parse --short HEAD)"
done

notes=${1:-$(git log -1 --format=%B -G "version.*$version" -i -- "$version_file")}
[ -n "$notes" ] || notes=$(git log -1 --format=%B)

forgejo() {
  local id body file size old
  if ! id=$(api GET "/releases/tags/$tag" 2>/dev/null | jq -er .id); then
    body=$(jq -n --arg tag "$tag" --arg notes "$notes" '{tag_name: $tag, name: $tag, body: $notes}')
    id=$(api POST /releases -H 'Content-Type: application/json' -d "$body" | jq -er .id)
  fi
  for file in $forgejo_needs; do
    size=$(api POST "/releases/$id/assets?name=$file" -F "attachment=@installers/$file" | jq -r .size)
    [ "$size" = "$(stat -f %z "installers/$file")" ] || fail "$file did not arrive whole"
    echo "$file"
  done
}

github() {
  local file digest
  # A draft until every file is there.
  if ! gh release view "$tag" -R "$gh_repo" >/dev/null 2>&1; then
    printf '%s\n' "$notes" |
      gh release create "$tag" -R "$gh_repo" --draft --verify-tag --title "$tag" --notes-file - >/dev/null
  fi
  for file in $github_needs; do
    try gh release upload "$tag" "installers/$file" -R "$gh_repo" --clobber
    digest=$(try gh release view "$tag" -R "$gh_repo" --json assets -q ".assets[] | select(.name == \"$file\") | .digest")
    [ "$digest" = "sha256:$(shasum -a 256 "installers/$file" | cut -d' ' -f1)" ] || fail "$file did not arrive whole on GitHub"
    echo "$file"
  done
  try gh release edit "$tag" -R "$gh_repo" --draft=false --latest >/dev/null
}

if [ -n "$forgejo_needs$github_needs" ]; then
  git rev-parse -q --verify "refs/tags/$tag" >/dev/null || git tag "$tag"
  try git push -q "$url" "refs/tags/$tag"
  try git push -q "$(git remote get-url origin-gh)" "refs/tags/$tag"
fi
if [ -n "$forgejo_needs" ]; then say "Release $tag to Forgejo"; forgejo; fi
if [ -n "$github_needs" ]; then say "Release $tag to GitHub"; github; fi

# Only now, when the new release is complete: there is always something to download.
say "Deleting the older releases from Forgejo and this Mac"
api GET "/releases?limit=50" | jq -r --arg t "$tag" '.[] | select(.tag_name != $t) | "\(.id) \(.tag_name)"' |
  while read -r id old; do
    api DELETE "/releases/$id" >/dev/null
    echo "$old"
  done
for file in installers/*.dmg installers/*.exe installers/*.apk; do
  [ -f "$file" ] || continue
  case " ${files[*]} " in *" ${file#installers/} "*) ;; *) rm "$file"; echo "$file" ;; esac
done

say "Done: $tag"
echo "https://$server/$repo/releases/tag/$tag"
echo "https://github.com/$gh_repo/releases/tag/$tag"
