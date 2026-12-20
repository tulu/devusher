# Config errors

[← Documentation](README.md)

devusher checks the whole config before it does anything else. At the first problem it prints one
line on stderr naming the file, the service (its position, and its name when it has a valid one)
and the field, says what is expected, and exits with code 1. The window, `--list` and `--check`
print the same line. For example, with `"tcp": "5432"` in the second service:

```text
devusher: ./devusher.json: service #2 "Postgres": "tcp" must be a port number between 1 and 65535 (the host is always localhost)
```

JSON syntax errors keep the line and column (`invalid JSON at line 4 column 3: trailing comma`).
Unknown fields are rejected, not ignored, so a typo such as `"chek"` is caught; the message lists
the known fields. Text taken from the config (names, values, field names) and the config path are
shown escaped and cut to 80 characters, and `name` and `group` may not contain control characters.
A UTF-8 byte order mark at the start of the file is accepted.
