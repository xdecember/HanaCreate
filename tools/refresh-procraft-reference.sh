#!/usr/bin/env bash
set -euo pipefail

ROOT="$(git rev-parse --show-toplevel)"
cd "$ROOT"

# The project moved from artcraft-android/procraft to bearcraft-studios/procraft on 2026-12-03.
# GitHub redirects the old path, but naming the canonical repository keeps the fetch obvious.
UPSTREAM_URL="${HANACREATE_UPSTREAM_URL:-$(git remote get-url upstream 2>/dev/null || printf '%s' https://github.com/bearcraft-studios/procraft.git)}"

git fetch "$UPSTREAM_URL" --prune
git fetch "$UPSTREAM_URL" main

for pr in 498 499 500 501 507 509 515 520 523 525 473 478 431 407 288 200 99 142 9 116; do
  ref="refs/hanacreate/procraft/pr/$pr"
  if git fetch "$UPSTREAM_URL" "refs/pull/$pr/head:$ref"; then
    printf 'PR %-4s %s\n' "$pr" "$(git rev-parse --short "$ref")"
  else
    printf 'PR %-4s unavailable; keeping any previously fetched reference\n' "$pr" >&2
  fi
done

for sha in \
  9056e971a17b6421d95c42ec1d1dd295e616904b \
  8f1ff135d49170763efe8aea9822d6d97946091f \
  4cfee9ae0461760e5150ae6b259f760a8dc47c59 \
  d4574a8b603cc330432a2bf19acc5b0bab0be701 \
  11616c814a23f27ce896e886a2e58d5b4bf3c6be \
  20b8c11a90d0c6a54af6ba14e15b8aa7da8ec4a9 \
  3da3d9b19b88a31236bbdfaec01f4ab94bbf3993 \
  56c07d4747322b56ed478768c8856cab333ae341 \
  4650cb76bd2542e13283574aa3c3f44a75d6a9c0 \
  af54636afa8e0eb97260889e6ed0a8cf0f70b5d2 \
  6fd87778fce8a9a33ba3e86214789b826772345c \
  7ab3c57be48c2203be8d37051deba9650d6ff667 \
  e6f7319f2454351ce348e36ecf92c0ff166b11db \
  23a31e572af117f69891e024ecdbd4a20085392b \
  59f01d78d8a766c34c5163a5ebe6034e1c5ef3b7 \
  2daf9fddf2f9543c8c1f3a49655b0bf735a3d103 \
  3b7259a053ee46d49e9c8f29339885aa45d3d6ac \
  0c07f7f15a25fbee82f32b4cf39c0f736e5bc3f5 \
  a3840c2a10d455011ede963cf98f64cecc5db23a \
  eb917c7fd5c2e603a94f6eeb2498877e9129db08 \
  5ce9a0e8c72f456b3ce09edd6ddbff6d0bf48ac1 \
  35a9b0310d00c647f6e713ec2fef5c436fa4114f \
  8d0846df32825c49eb3bf45db8ee2716f6575853 \
  c70e7ca92ccf118fa68e00281362563f0dd76b57 \
  54383b4d22ffaef2eb8f4bc98f46135e48783097 \
  2e345ef663d1a4bbb2a0624b90b024b28e8ab4e7 \
  840ad6d9ad6ab47dbe1fe14b605680e97f348cbb \
  1aa78dce4c57338e9a8c9d7a88686c9a0181a56f \
  9d1d4f1dcc1ce41e0d0d03d5fad76f9d64da432d \
  c2718a9658cdfeb13f6df11d514d39defde3e7ee; do
  if ! git rev-parse --verify --quiet "$sha^{commit}" >/dev/null; then
    git fetch "$UPSTREAM_URL" "$sha" >/dev/null 2>&1 || true
  fi
  short="$(printf '%s' "$sha" | cut -c1-12)"
  if ! git cat-file -e "$sha^{commit}" 2>/dev/null; then
    printf 'commit %-12s unavailable upstream\n' "$short" >&2
    continue
  fi
  git update-ref "refs/hanacreate/procraft/commit/$short" "$sha"
  printf 'commit %-12s %s\n' "$short" "$(git show -s --format=%s "$sha")"
done

printf '\nReference refresh complete. No branch was checked out or merged.\n'
