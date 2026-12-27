# Groups

[← Documentation](README.md)

Services with the same `group` are listed together in the sidebar under a header that can be
collapsed and expanded with a click (or Enter / Space when it has focus). Groups appear in the
order of their first service in the config, and services keep their config order inside each
group, even when services of different groups are mixed in the file. Services without a group
(or with an empty one) go last, under "Ungrouped". Group names are trimmed and compared exactly
(case-sensitive). If no service has a group, the sidebar is a plain list with no headers.

A collapsed header shows how many services it holds and one dot for all of them: red if any is
down, green if every checked service is up, grey otherwise. Selecting a service in a collapsed
group (with `Cmd+1..9` on macOS or `Ctrl+1..9` on Windows and Linux, for example) expands it.
Every group starts expanded: which ones are collapsed is not remembered yet.
