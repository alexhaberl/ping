#!/bin/sh
# check-ldd.sh - make sure that a binary links only the permitted libraries.
#
# Usage: check-ldd.sh BINARY [ALLOWED_PATTERN]
#
# The script reads the NEEDED entries of the ELF file with readelf, so it
# also works for a binary of a different architecture. ALLOWED_PATTERN is an
# extended regular expression for one library name. The default is the list
# of docs/spec.md section 9.1. A static binary has no NEEDED entry and passes.
#
# Exit status:
#   0  All libraries are permitted.
#   1  The binary links a library that is not permitted.
#   2  Usage error, or readelf did not read the file.

set -eu

default_pattern='^(libc\.so\.6|libm\.so\.6|libgcc_s\.so\.1|ld-linux-.*\.so\..*|libdl\.so\.2|libpthread\.so\.0)$'

if [ $# -lt 1 ] || [ $# -gt 2 ]; then
    echo "Usage: check-ldd.sh BINARY [ALLOWED_PATTERN]" >&2
    exit 2
fi
binary=$1
pattern=${2:-$default_pattern}

if ! dynamic=$(readelf -d "$binary" 2>&1); then
    echo "readelf did not read $binary: $dynamic" >&2
    exit 2
fi

# Print the library name of each NEEDED line: "... (NEEDED) Shared library: [libc.so.6]".
needed=$(printf '%s\n' "$dynamic" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p')

status=0
for library in $needed; do
    if printf '%s\n' "$library" | grep -Eq "$pattern"; then
        echo "permitted: $library"
    else
        echo "NOT PERMITTED: $library" >&2
        status=1
    fi
done

if [ "$status" -ne 0 ]; then
    echo "$binary links a library that is not on the list. See docs/spec.md section 9.1." >&2
fi
exit "$status"
