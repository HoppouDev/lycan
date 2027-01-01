#!/bin/sh
# Fails when a comment or a Markdown file breaks the punctuation rule.
em_dash=$(printf '\342\200\224')
status=0
if git grep -nE "//.*$em_dash" -- '*.rs' '*.wesl' '*.slint' ':!crates/lycan_window/ui/material' ':!vendor'; then status=1; fi
if git grep -n "$em_dash" -- '*.md' ':!vendor'; then status=1; fi
if git grep -nE '^[[:space:]]*//([^/!].*)?;' -- '*.rs' '*.wesl' '*.slint' ':!crates/lycan_window/ui/material' ':!vendor'; then status=1; fi
exit "$status"
