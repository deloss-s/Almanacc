#!/usr/bin/env bash
# Publishes the files of this version in installers/ as release v<version> on both git servers:
# Forgejo (remote origin, with the login git uses for it) and GitHub (remote origin-gh, needs gh
# signed in). Forgejo keeps only this release: the older ones are deleted once every file has
# arrived whole. GitHub keeps all of them. Tags stay everywhere.
#   scripts/release.sh            the notes are the message of the last commit
#   scripts/release.sh "Notes"    other notes
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(node -p 'require("./src-tauri/tauri.conf.json").version')
tag="v$version"
fail() { echo "$1" >&2; exit 1; }

shopt -s nullglob
files=(installers/Almanacc-"$version"-*)
[ ${#files[@]} -eq 3 ] || fail "installers/ needs the macOS, Windows and Android files of $version, it has ${#files[@]}"
[ "$(git branch --show-current)" = main ] || fail "Switch to main first"
[ -z "$(git status --porcelain)" ] || fail "Commit the changes first"
head=$(git rev-parse HEAD)
for remote in origin origin-gh; do
  pushed=$(git ls-remote "$(git remote get-url "$remote")" refs/heads/main | cut -f1)
  [ "$head" = "$pushed" ] || fail "Push main to $remote first"
done
gh auth status >/dev/null 2>&1 || fail "Sign in to GitHub first: gh auth login"
if commit=$(git rev-parse -q --verify "refs/tags/$tag^{commit}"); then
  [ "$commit" = "$head" ] || fail "$tag is already another commit. Raise the version in src-tauri/tauri.conf.json"
else
  git tag "$tag"
fi
notes=${1:-$(git log -1 --format=%B)}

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
    curl -sS --fail-with-body -K - -X "$method" "https://$server/api/v1/repos/$repo$path" "$@"
}

forgejo() {
  local id body file name old size
  git push -q "$url" "refs/tags/$tag"
  if ! id=$(api GET "/releases/tags/$tag" 2>/dev/null | jq -er .id); then
    body=$(jq -n --arg tag "$tag" --arg notes "$notes" '{tag_name: $tag, name: $tag, body: $notes}')
    id=$(api POST /releases -H 'Content-Type: application/json' -d "$body" | jq -er .id)
  fi
  for file in "${files[@]}"; do
    name=$(basename "$file")
    old=$(api GET "/releases/$id/assets" | jq -r --arg n "$name" '.[] | select(.name == $n) | .id')
    [ -z "$old" ] || api DELETE "/releases/$id/assets/$old" >/dev/null
    size=$(api POST "/releases/$id/assets?name=$name" -F "attachment=@$file" | jq -r .size)
    [ "$size" = "$(stat -f %z "$file")" ] || fail "$name did not arrive whole"
  done
  for old in $(api GET "/releases?limit=50" | jq -r --arg tag "$tag" '.[] | select(.tag_name != $tag) | .id'); do
    api DELETE "/releases/$old" >/dev/null
    echo "Deleted the older release $old from Forgejo"
  done
  echo "https://$server/$repo/releases/tag/$tag"
}

github() {
  local file name digest
  git push -q "$(git remote get-url origin-gh)" "refs/tags/$tag"
  if gh release view "$tag" -R "$gh_repo" >/dev/null 2>&1; then
    gh release upload "$tag" "${files[@]}" -R "$gh_repo" --clobber
  else
    printf '%s\n' "$notes" |
      gh release create "$tag" "${files[@]}" -R "$gh_repo" --verify-tag --title "$tag" --notes-file - >/dev/null
  fi
  for file in "${files[@]}"; do
    name=$(basename "$file")
    digest=$(gh release view "$tag" -R "$gh_repo" --json assets -q ".assets[] | select(.name == \"$name\") | .digest")
    [ "$digest" = "sha256:$(shasum -a 256 "$file" | cut -d' ' -f1)" ] || fail "$name did not arrive whole on GitHub"
  done
  echo "https://github.com/$gh_repo/releases/tag/$tag"
}

forgejo
github
