/* The program around SQLite in tickets 25 and 26 of sdb-os. It is started under a name,
   NAME, runs the SQL of the file NAME.sql on the database that the first line of that file
   names ("--db FILE"), and prints every row as one line, "NAME: a|b|c". Everything else is
   SQLite 3.46.0 and musl, as they are. See /usr/local/share/sdb-os/build.txt. */
#include "sqlite3.h"
#include <stdio.h>
#include <string.h>
#include <sys/auxv.h>

static const char *me;
/* Lives in memory of its own for each thread: the C library finds what is in it with the
   program headers, and those with the aux vector. */
static _Thread_local int kept = 2026;

static int row(void *x, int n, char **v, char **c) {
    printf("%s: ", me);
    for (int i = 0; i < n; i++) printf("%s%s", i ? "|" : "", v[i] ? v[i] : "NULL");
    printf("\n");
    return 0;
}

int main(int argc, char **argv) {
    static char text[65536], name[80], db[80], out[8192];
    sqlite3 *d;
    char *why = 0;
    me = argv[0];
    /* One line is one writev: programs that print at the same time do not mix them. */
    setvbuf(stdout, out, _IOLBF, sizeof out);
    if (kept != 2026 || getauxval(AT_PAGESZ) != 4096 || !getauxval(AT_RANDOM)) {
        printf("%s: the aux vector lacks AT_PHDR, AT_PHENT, AT_PHNUM, AT_PAGESZ or AT_RANDOM\n", me);
        return 3;
    }
    snprintf(name, sizeof name, "%s.sql", me);
    FILE *f = fopen(name, "r");
    if (!f) {
        printf("%s: cannot open %s\n", me, name);
        return 2;
    }
    size_t len = fread(text, 1, sizeof text - 1, f);
    fclose(f);
    text[len] = 0;
    if (sscanf(text, "--db %63s", db) != 1) {
        printf("%s: the first line of %s names no database\n", me, name);
        return 2;
    }
    int r = sqlite3_open(db, &d);
    if (r == SQLITE_OK) r = sqlite3_exec(d, text, row, 0, &why);
    if (r != SQLITE_OK)
        printf("%s: error %d: %s\n", me, sqlite3_extended_errcode(d), why ? why : sqlite3_errmsg(d));
    int c = sqlite3_close(d);
    if (c != SQLITE_OK) printf("%s: close %d\n", me, c);
    return r != SQLITE_OK;
}
