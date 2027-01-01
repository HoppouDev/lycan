#!/bin/sh
# Fails when a comment is no sentence on a single line, a summary has several lines, or `//!` is missing.
git ls-files -z '*.rs' '*.wesl' '*.slint' ':!crates/lycan_window/ui/material' ':!vendor' | xargs -0 awk '
function fail(why) { printf "%s:%d: %s: %s\n", FILENAME, FNR, why, $0; bad = 1 }
FNR == 1 {
  before = ""; lines = 0
  # Slint has no docs for modules.
  if (FILENAME !~ /\.slint$/ && $0 !~ /^\/\/! /) fail("no //! at the top")
}
{
  line = $0; sub(/^[ \t]+/, "", line)
  kind = line ~ /^\/\/!/ ? "module" : line ~ /^\/\/\// ? "doc" : line ~ /^\/\// ? "comment" : "code"
  if (kind == "comment") {
    if (before == "comment") fail("comment over several lines")
    if (line !~ /^\/\/ [A-Z0-9`]/) fail("no capital letter")
    if (line !~ /[.:?!]$/) fail("no full stop")
  }
  if (kind == "doc" || kind == "module") {
    lines = kind == before ? lines + 1 : 1
    if (lines == 2 && line !~ /^\/\/[\/!]$/) fail("summary over several lines")
  }
  if (kind != "code" && tolower(line) ~ /(^|[^a-z])(basically|simply|just|note that|this function)([^a-z]|$)/) fail("filler")
  before = kind
}
END { exit bad }'
