#!/usr/bin/env python3
"""R103 E1: the contract checker.

Reads a JSON document on stdin (or --json-in) and prints a JSON document
with the violations:

    {"passed": [0, 1, ...],
     "statements": [{"sql": "...", "kind": "select"}, ...]}
    -> {"violations": [{"index": i, "rule": ..., "ticket": n|null,
                        "detail": ..., "sql": "..."}]}

The rules are written from the ticket texts in
campaigns/sdb-sql/stages/*/prompt.md, not from the generator:

- every table an INSERT/SELECT/UPDATE/DELETE names is declared (created
  earlier in the script);
- every `q.c` qualifier names a table or alias declared in the statement;
- a CREATE TABLE has 2-6 columns (ticket 0);
- no comparison mixes TEXT with a number and `length` takes TEXT;
- a construct only appears after the ticket that states it.

A statement with `"kind": "probe"` is a deliberate error probe (missing
table/column, arity, type, duplicate, txn) and is not contract-checked;
the differential suite grades it by its error class.

The script always exits 0 and prints JSON; `--check` exits 1 when a
violation exists, for the audit tool.
"""
import json
import re
import sys

# A construct and the first ticket whose prompt states it.
FEATURES = [
    ("distinct", 2, re.compile(r"^\s*select\s+distinct\b", re.I)),
    ("order by", 2, re.compile(r"\border\s+by\b", re.I)),
    ("limit", 2, re.compile(r"\blimit\b", re.I)),
    ("offset", 2, re.compile(r"\boffset\b", re.I)),
    ("update", 3, re.compile(r"^\s*update\b", re.I)),
    ("delete", 3, re.compile(r"^\s*delete\b", re.I)),
    ("transaction", 6, re.compile(r"^\s*(begin|commit|rollback)\b", re.I)),
    ("aggregate", 7, re.compile(r"\b(count|sum|min|max|avg)\s*\(", re.I)),
    ("group by", 7, re.compile(r"\bgroup\s+by\b", re.I)),
    ("having", 7, re.compile(r"\bhaving\b", re.I)),
    ("join", 8, re.compile(r"\b(inner|left|right|full|cross)?\s*join\b", re.I)),
    ("subquery", 10, re.compile(r"\(\s*select\b", re.I)),
    ("in list", 10, re.compile(r"\bin\s*\(", re.I)),
    ("exists", 10, re.compile(r"\bexists\s*\(", re.I)),
    ("index", 11, re.compile(r"\b(create|drop)\s+(unique\s+)?index\b", re.I)),
    ("alter", 13, re.compile(r"^\s*alter\s+table\b", re.I)),
    ("drop table", 13, re.compile(r"^\s*drop\s+table\b", re.I)),
    ("explain", 14, re.compile(r"^\s*explain\b", re.I)),
    ("show stats", 14, re.compile(r"^\s*show\s+stats\b", re.I)),
    ("replication", 19, re.compile(r"^\s*show\s+(role|lsn|repl|cluster)\b", re.I)),
]

AGGREGATES = {"count", "sum", "min", "max", "avg"}
FUNCTIONS = {"length", "upper", "lower", "abs", "coalesce"}
NUMERIC = {"integer", "real", "int", "numeric"}
CLAUSE = {"where", "group", "having", "order", "limit", "offset", "join",
          "inner", "left", "right", "full", "cross", "on", "using", "as",
          "set", "values", "select"}
TOKEN_RE = re.compile(r"""
    (?P<ws>\s+)
  | (?P<str>'(?:[^']|'')*')
  | (?P<num>\d+)
  | (?P<id>[A-Za-z_][A-Za-z0-9_]*)
  | (?P<op><>|!=|<=|>=|\|\||[-+*/%=<>])
  | (?P<punc>[(),.;])
""", re.X)


def lex(sql):
    out = []
    i = 0
    while i < len(sql):
        m = TOKEN_RE.match(sql, i)
        if not m:
            return None
        i = m.end()
        kind = m.lastgroup
        if kind == "ws":
            continue
        out.append((kind, m.group()))
    return out


def ident(tok):
    return tok[0] == "id" and tok[1].lower()


def kw(tok, *words):
    return tok[0] == "id" and tok[1].lower() in words


def matching(tokens, i):
    depth = 0
    for j in range(i, len(tokens)):
        if tokens[j] == ("punc", "("):
            depth += 1
        elif tokens[j] == ("punc", ")"):
            depth -= 1
            if depth == 0:
                return j
    return len(tokens) - 1


def top_level_commas(tokens):
    parts = []
    start = 0
    depth = 0
    for i, t in enumerate(tokens):
        if t == ("punc", "("):
            depth += 1
        elif t == ("punc", ")"):
            depth -= 1
        elif t == ("punc", ",") and depth == 0:
            parts.append(tokens[start:i])
            start = i + 1
    parts.append(tokens[start:])
    return parts


def column_type(def_tokens):
    for t in def_tokens[1:]:
        if t[0] == "id" and t[1].lower() in ("integer", "int", "real", "text"):
            return t[1].lower()
    return None


def create_table(tokens, schema, passed):
    i = 0
    while i < len(tokens) and not kw(tokens[i], "table"):
        i += 1
    i += 1
    if i < len(tokens) and kw(tokens[i], "if"):
        i += 3
    if i >= len(tokens) or not ident(tokens[i]):
        return
    name = tokens[i][1].lower()
    i += 1
    while i < len(tokens) and tokens[i] != ("punc", "("):
        i += 1
    if i >= len(tokens):
        return
    end = matching(tokens, i)
    defs = top_level_commas(tokens[i + 1:end])
    defs = [d for d in defs if d]
    table_constraints = {"primary", "unique", "check", "foreign", "constraint"}
    columns = [d for d in defs if ident(d[0]) and d[0][1].lower() not in table_constraints]
    if not 2 <= len(columns) <= 6:
        raise Violation(
            "columns",
            "CREATE TABLE %s has %d column(s) (ticket 0: 2-6)"
            % (name, len(columns)),
        )
    cols = {}
    for d in columns:
        cols[d[0][1].lower()] = column_type(d)
    if len(columns) != len(defs) and 9 not in passed:
        raise Violation("syntax", "a table constraint needs ticket 9", 9)
    for d in columns:
        low_def = " ".join(t[1].lower() for t in d)
        for cname in ("primary", "unique", "not null", "default", "references", "check"):
            if cname in low_def and 9 not in passed:
                raise Violation("syntax", "a %s constraint needs ticket 9" % cname, 9)
    schema[name] = cols


class Violation(Exception):
    def __init__(self, rule, detail, ticket=None):
        super().__init__(detail)
        self.rule = rule
        self.detail = detail
        self.ticket = ticket


def _one_ref(tokens, j):
    """(table, alias, next_index) for one table reference at j."""
    if j < len(tokens) and tokens[j] == ("punc", "("):
        j = matching(tokens, j) + 1
        alias = None
        if j < len(tokens) and kw(tokens[j], "as"):
            j += 1
        if j < len(tokens) and ident(tokens[j]):
            alias = tokens[j][1].lower()
            j += 1
        return None, alias, j
    if j >= len(tokens) or not ident(tokens[j]):
        return None, None, j
    table = tokens[j][1].lower()
    j += 1
    alias = None
    if j < len(tokens) and kw(tokens[j], "as"):
        j += 1
        if j < len(tokens) and ident(tokens[j]):
            alias = tokens[j][1].lower()
            j += 1
    elif j < len(tokens) and ident(tokens[j]) and \
            tokens[j][1].lower() not in CLAUSE:
        alias = tokens[j][1].lower()
        j += 1
    return table, alias, j


def table_refs(tokens):
    """(pairs, comma_join) from FROM/JOIN/UPDATE/DELETE/INSERT/ALTER."""
    refs = []
    comma_join = False
    i = 0
    while i < len(tokens):
        t = tokens[i]
        low = t[1].lower() if t[0] == "id" else None
        if low in ("from", "join", "update", "into"):
            j = i + 1
            table, alias, j = _one_ref(tokens, j)
            if table or alias:
                refs.append((table, alias))
            # A FROM list: `t a, t2 b INNER JOIN ...`.
            while low == "from" and j < len(tokens):
                if tokens[j] == ("punc", ","):
                    comma_join = True
                    j += 1
                    table, alias, j = _one_ref(tokens, j)
                    if table or alias:
                        refs.append((table, alias))
                    continue
                if kw(tokens[j], "inner", "left", "right", "full", "cross", "join"):
                    while j < len(tokens) and kw(tokens[j], "inner", "left", "right",
                                                 "full", "cross", "outer", "join"):
                        j += 1
                    table, alias, j = _one_ref(tokens, j)
                    if table or alias:
                        refs.append((table, alias))
                    continue
                if kw(tokens[j], "on"):
                    # Skip the join condition to its top-level comma or
                    # the next join/clause; a comma after ON starts
                    # another table in the FROM list.
                    j += 1
                    depth = 0
                    while j < len(tokens):
                        if tokens[j] == ("punc", "("):
                            depth += 1
                        elif tokens[j] == ("punc", ")"):
                            if depth == 0:
                                break
                            depth -= 1
                        elif depth == 0 and tokens[j] == ("punc", ","):
                            comma_join = True
                            break
                        elif depth == 0 and kw(
                            tokens[j], "where", "group", "having", "order",
                            "limit", "offset", "join", "inner", "left",
                            "right", "full", "cross",
                        ):
                            break
                        j += 1
                    continue
                if kw(tokens[j], "using"):
                    j += 1
                    if j < len(tokens) and tokens[j] == ("punc", "("):
                        j = matching(tokens, j) + 1
                    continue
                break
            i = j
            continue
        i += 1
    return refs, comma_join


def declared(tokens, schema):
    tables = set()
    aliases = {}
    refs, _comma = table_refs(tokens)
    for table, alias in refs:
        if table:
            tables.add(table)
        if alias:
            aliases[alias] = table
    # Tables named by CREATE/ALTER/DROP/INDEX ... ON also count as
    # declared for the qualifier rule.
    for i, t in enumerate(tokens):
        if kw(t, "table") and i + 1 < len(tokens) and ident(tokens[i + 1]):
            tables.add(tokens[i + 1][1].lower())
        if kw(t, "index"):
            for j in range(i, min(i + 8, len(tokens))):
                if kw(tokens[j], "on") and j + 1 < len(tokens) and ident(tokens[j + 1]):
                    tables.add(tokens[j + 1][1].lower())
    return tables, aliases


def column_of(qualifier, column, schema, aliases):
    table = qualifier if qualifier in schema else aliases.get(qualifier)
    if table in schema:
        return schema[table].get(column)
    for cols in schema.values():
        if column in cols and qualifier in (None, ""):
            return cols.get(column)
    return None


def type_of(tokens, i, schema, aliases):
    """The type of the operand ending at index i (inclusive)."""
    if i < 0:
        return None
    t = tokens[i]
    if t[0] == "str":
        return "text"
    if t[0] == "num":
        return "integer"
    if t == ("punc", ")"):
        start = i
        depth = 0
        while start >= 0:
            if tokens[start] == ("punc", ")"):
                depth += 1
            elif tokens[start] == ("punc", "("):
                depth -= 1
                if depth == 0:
                    break
            start -= 1
        if start < 0:
            return None
        if start > 0 and ident(tokens[start - 1]):
            name = tokens[start - 1][1].lower()
            if name in ("length",):
                return "integer"
            if name in ("upper", "lower"):
                return "text"
            if name in ("abs", "count", "sum"):
                return "integer"
            if name == "avg":
                return "real"
            if name in ("min", "max", "coalesce"):
                return arg_type(tokens, start, schema, aliases)
        # A parenthesised expression: its last operator decides.
        return expr_type(tokens[start + 1:i], schema, aliases)
    if ident(t):
        name = t[1].lower()
        if i + 2 < len(tokens) and tokens[i + 1] == ("punc", ".") and ident(tokens[i + 2]):
            return column_of(name, tokens[i + 2][1].lower(), schema, aliases)
        if i > 0 and tokens[i - 1] == ("punc", ".") and i > 1 and ident(tokens[i - 2]):
            q = tokens[i - 2][1].lower()
            return column_of(q, name, schema, aliases)
        return bare_column_type(name, schema)
    return None


def arg_type(tokens, open_i, schema, aliases):
    end = matching(tokens, open_i)
    if open_i + 1 < end:
        return type_of(tokens, open_i + 1, schema, aliases)
    return None


def expr_type(tokens, schema, aliases):
    if not tokens:
        return None
    # `||` is text; arithmetic is integer; comparisons/boolean give
    # integer. The generator keeps both sides of a comparison to one type.
    for t in tokens:
        if t == ("op", "||"):
            return "text"
    for t in tokens:
        if t[0] == "op" and t[1] in "+-*/%":
            return "integer"
    return type_of(tokens, len(tokens) - 1, schema, aliases)


def bare_column_type(name, schema):
    found = set()
    for cols in schema.values():
        if name in cols:
            found.add(cols[name])
    return found.pop() if len(found) == 1 else None


def check_types(tokens, schema, aliases):
    for i, t in enumerate(tokens):
        if t[0] == "id" and t[1].lower() == "length":
            j = i + 1
            if j < len(tokens) and tokens[j] == ("punc", "("):
                arg = arg_type(tokens, j, schema, aliases)
                if arg is not None and arg not in ("text",):
                    raise Violation(
                        "type",
                        "length() of a %s expression (ticket 1 states length of TEXT)"
                        % arg,
                    )
        if t[0] != "op" or t[1] not in ("=", "<>", "!=", "<", "<=", ">", ">="):
            continue
        left = type_of(tokens, i - 1, schema, aliases)
        right = type_of(tokens, i + 1, schema, aliases)
        if left and right:
            lnum = left in NUMERIC
            rnum = right in NUMERIC
            if lnum != rnum:
                left_txt = " ".join(x[1] for x in tokens[max(0, i - 8):i])
                right_txt = " ".join(x[1] for x in tokens[i + 1:i + 8])
                raise Violation(
                    "type",
                    "a comparison mixes %s and %s near `%s %s %s` "
                    "(ticket 1: never mix types)"
                    % (left, right, left_txt, t[1], right_txt),
                )


def check_statement(sql, passed, schema):
    tokens = lex(sql)
    if tokens is None:
        raise Violation("syntax", "the statement is not lexable: %r" % sql)
    low = " ".join(t[1].lower() for t in tokens)
    for name, ticket, pat in FEATURES:
        if pat.search(sql) and ticket not in passed:
            raise Violation(
                "syntax",
                "%s needs ticket %d, which has not passed" % (name, ticket),
                ticket,
            )
    is_create = bool(re.match(r"^\s*create\s+table\b", sql, re.I))
    if is_create:
        try:
            create_table(tokens, schema, passed)
        except Violation:
            raise
    is_alter = bool(re.match(r"^\s*alter\s+table\b", sql, re.I))
    if is_alter:
        alter_table(tokens, schema)
    is_drop = bool(re.match(r"^\s*drop\s+table\b", sql, re.I))
    if is_drop:
        for i, t in enumerate(tokens):
            if kw(t, "table") and i + 1 < len(tokens) and ident(tokens[i + 1]):
                schema.pop(tokens[i + 1][1].lower(), None)
    tables, aliases = declared(tokens, schema)
    _refs, comma_join = table_refs(tokens)
    if comma_join and 8 not in passed:
        raise Violation("syntax", "a comma join needs ticket 8", 8)
    known = tables | set(aliases) | set(schema)
    for i in range(2, len(tokens)):
        if tokens[i - 1] == ("punc", ".") and ident(tokens[i - 2]) and ident(tokens[i]):
            q = tokens[i - 2][1].lower()
            if q not in known:
                raise Violation(
                    "alias",
                    "alias %r is used but not declared (ticket 8: every alias is in FROM)"
                    % q,
                )
    for table, _alias in _refs:
        if table and table not in schema and not is_create:
            # A subquery's alias is handled above; a real unknown table is
            # a contract violation (a probe is exempt by kind).
            raise Violation(
                "table",
                "table %r is used but not created (ticket 0: a table is declared)"
                % table,
            )
    check_types(tokens, schema, aliases)


def alter_table(tokens, schema):
    i = 0
    while i < len(tokens) and not kw(tokens[i], "table"):
        i += 1
    if i + 1 >= len(tokens) or not ident(tokens[i + 1]):
        return
    table = tokens[i + 1][1].lower()
    cols = schema.setdefault(table, {})
    rest = [t[1].lower() for t in tokens[i + 2:]]
    action = None
    for k in range(i + 2, len(tokens)):
        if kw(tokens[k], "add", "drop", "rename"):
            action = tokens[k][1].lower()
            break
    if action == "add" and "column" in rest:
        j = next((k for k, t in enumerate(tokens)
                  if t[0] == "id" and t[1].lower() == "column"), None)
        if j is not None:
            j += 1
            if_not_exists = False
            if j < len(tokens) and kw(tokens[j], "if"):
                j += 1
                if j < len(tokens) and kw(tokens[j], "not"):
                    j += 1
                if j < len(tokens) and kw(tokens[j], "exists"):
                    if_not_exists = True
                    j += 1
            if j < len(tokens) and ident(tokens[j]):
                name = tokens[j][1].lower()
                # ticket 13: ADD COLUMN IF NOT EXISTS on an existing column
                # is a no-op; never overwrite the declared type.
                if not (if_not_exists and name in cols):
                    cols[name] = column_type(tokens[j:])
    elif action == "rename":
        # `RENAME TO new` (table) or `RENAME COLUMN a TO b` (column).
        rename_at = next(k for k in range(i + 2, len(tokens))
                         if kw(tokens[k], "rename"))
        if rename_at + 1 < len(tokens) and kw(tokens[rename_at + 1], "to"):
            if rename_at + 2 < len(tokens) and ident(tokens[rename_at + 2]):
                schema[tokens[rename_at + 2][1].lower()] = cols
                schema.pop(table, None)
        elif rename_at + 1 < len(tokens) and kw(tokens[rename_at + 1], "column"):
            if rename_at + 2 < len(tokens) and ident(tokens[rename_at + 2]) \
                    and rename_at + 3 < len(tokens) and kw(tokens[rename_at + 3], "to") \
                    and rename_at + 4 < len(tokens) and ident(tokens[rename_at + 4]):
                old = tokens[rename_at + 2][1].lower()
                new = tokens[rename_at + 4][1].lower()
                if old in cols:
                    cols[new] = cols.pop(old)
    elif action == "drop" and "column" in rest:
        for k, t in enumerate(tokens):
            if t[0] == "id" and t[1].lower() == "column":
                k += 1
                if k < len(tokens) and kw(tokens[k], "if"):
                    k += 2
                if k < len(tokens) and ident(tokens[k]):
                    cols.pop(tokens[k][1].lower(), None)
                break


def check(doc):
    passed = set(doc.get("passed") or [])
    schema = {}
    violations = []
    for index, item in enumerate(doc.get("statements") or []):
        sql = item.get("sql") or ""
        kind = (item.get("kind") or "").lower()
        if kind == "probe":
            continue
        try:
            check_statement(sql, passed, schema)
        except Violation as v:
            violations.append({
                "index": index,
                "rule": v.rule,
                "ticket": v.ticket,
                "detail": v.detail,
                "sql": sql,
            })
    return {"violations": violations}


def main(argv):
    path = None
    check_only = False
    i = 1
    while i < len(argv):
        if argv[i] == "--json-in" and i + 1 < len(argv):
            path = argv[i + 1]
            i += 2
        elif argv[i] == "--check":
            check_only = True
            i += 1
        else:
            print("usage: contract-check.py [--json-in PATH] [--check]",
                  file=sys.stderr)
            return 2
    try:
        doc = json.load(open(path) if path else sys.stdin)
    except Exception as e:
        print("contract-check: %s" % e, file=sys.stderr)
        return 2
    out = check(doc)
    print(json.dumps(out))
    if check_only and out["violations"]:
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
