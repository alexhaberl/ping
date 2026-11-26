---
id: F040
title: Import the target list of the old Windows Ping Tool
status: done
phase: P08
tags: [format, gui]
decisions: []
files: [crates/pingtool-core/src/hostfile.rs, crates/pingtool-gui/src/app.rs, docs/spec.md, README.md]
---

## Goal
An import recognizes the target list of the old Windows tool by its title '* Ping Tool Targetlist' and takes the first IPv4 address of each line. The rest of each line is ignored.

## Requirements

## Acceptance
- parse_for_import detects the target list of the old Windows Ping Tool by its title '* Ping Tool Targetlist' in the first 5 lines that are not empty (test legacy_target_list_gives_the_ipv4_addresses). Only the import reads it; parse() and hosts.csv do not.
- Each line gives its first IPv4 address (first_ipv4, the same matches as \b\d{1,3}(\.\d{1,3}){3}\b with octets 0 to 255, test first_ipv4_works_like_the_regular_expression). List numbers, names in parentheses and other text are ignored. Duplicates are counted. A text line without IPv4 is an error with its line number.
- decode_text reads UTF-8 (with BOM), UTF-16 LE/BE with BOM, and other bytes as Latin-1 (test decode_text_reads_utf16_utf8_and_code_pages). The GUI import uses it.
- The import report says that the file was a Ping Tool list. Spec 8.3 and the README describe it.
