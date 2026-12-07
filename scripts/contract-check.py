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
          "set", "values", "select", "union", "intersect", "except",
          "glob"}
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
    # Ticket 0 states INTEGER and TEXT; no REAL, INT or NUMERIC.
    for t in def_tokens[1:]:
        if t[0] == "id" and t[1].lower() in ("integer", "text"):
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
        ty = column_type(d)
        if ty is None:
            word = next((t[1] for t in d[1:] if t[0] == "id"), "?")
            raise Violation(
                "type",
                "column %s has type %s (ticket 0: INTEGER or TEXT)"
                % (d[0][1], word),
            )
        cols[d[0][1].lower()] = ty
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


def enclosing_scopes(tokens, i, schema, aliases):
    """The (tables, aliases) scopes around token i, innermost first: a
    subquery's own names shadow the outer query (R104 F2)."""
    stack = []
    for j in range(i):
        if tokens[j] == ("punc", "("):
            stack.append(j)
        elif tokens[j] == ("punc", ")"):
            if stack:
                stack.pop()
    scopes = []
    for open_i in reversed(stack):
        close = matching(tokens, open_i)
        if close <= i:
            continue
        if open_i + 1 < len(tokens) and kw(tokens[open_i + 1], "select"):
            part = tokens[open_i + 1:close]
            scopes.append((scope_tables(part), scope_aliases(part)))
    scopes.append((scope_tables(tokens), scope_aliases(tokens)))
    return scopes


def scoped_column_type(name, tokens, i, schema, aliases):
    for tables, _aliases in enclosing_scopes(tokens, i, schema, aliases):
        owners = [table for table in tables if name in schema.get(table, {})]
        if len(owners) == 1:
            return schema[owners[0]][name]
        if len(owners) > 1:
            # Ambiguous in this scope: no type, never a hash-order pick.
            return None
    return bare_column_type(name, schema)


def scoped_qualifier_table(qualifier, tokens, i, schema):
    """The table a qualifier names in the innermost visible scope."""
    for tables, aliases in enclosing_scopes(tokens, i, schema, {}):
        if qualifier in aliases:
            return aliases[qualifier]
        if qualifier in tables:
            return qualifier
    return qualifier if qualifier in schema else None


def scoped_qualified_type(qualifier, column, tokens, i, schema):
    for tables, aliases in enclosing_scopes(tokens, i, schema, {}):
        if qualifier in aliases:
            return schema.get(aliases[qualifier], {}).get(column)
        if qualifier in tables:
            return schema.get(qualifier, {}).get(column)
    return None



def type_of(tokens, i, schema, aliases, outer=None):
    """The type of the operand ending at index i (inclusive).

    R107 T1: `outer` is (statement_tokens, offset) when `tokens` is a
    slice of the statement (a parenthesised operand); column resolution
    then sees the enclosing query's scopes, not just the slice's.
    """
    if i < 0:
        return None
    base, off = outer if outer else (tokens, 0)
    t = tokens[i]
    if t[0] == "str":
        return "text"
    if t[0] == "num":
        return "integer"
    if t == ("punc", "("):
        end = matching(tokens, i)
        inner = tokens[i + 1:end]
        # A scalar subquery's column type is not a scalar expression here.
        if inner and kw(inner[0], "select"):
            return None
        return expr_type(inner, schema, aliases, (base, off + i + 1))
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
                return arg_type(tokens, start, schema, aliases, outer)
        # A parenthesised expression: its last operator decides.
        return expr_type(tokens[start + 1:i], schema, aliases, (base, off + start + 1))
    if ident(t):
        name = t[1].lower()
        if i + 2 < len(tokens) and tokens[i + 1] == ("punc", ".") and ident(tokens[i + 2]):
            return scoped_qualified_type(
                name, tokens[i + 2][1].lower(), base, off + i + 2, schema)
        if i > 0 and tokens[i - 1] == ("punc", ".") and i > 1 and ident(tokens[i - 2]):
            q = tokens[i - 2][1].lower()
            return scoped_qualified_type(q, name, base, off + i, schema)
        return scoped_column_type(name, base, off + i, schema, aliases)
    return None


def arg_type(tokens, open_i, schema, aliases, outer=None):
    end = matching(tokens, open_i)
    if open_i + 1 < end:
        return type_of(tokens, open_i + 1, schema, aliases, outer)
    return None


def expr_type(tokens, schema, aliases, outer=None):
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
    return type_of(tokens, len(tokens) - 1, schema, aliases, outer)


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


ALLOWED_KEYWORDS = {
    "select", "from", "where", "group", "by", "having", "order", "asc", "desc",
    "limit", "offset", "distinct", "as", "insert", "into", "values", "update",
    "set", "delete", "create", "table", "index", "unique", "drop", "alter",
    "add", "column", "rename", "to", "if", "not", "exists", "begin", "commit",
    "rollback", "explain", "show", "stats", "role", "lsn", "repl", "promote",
    "join", "inner", "left", "outer", "on", "using", "and", "or", "is", "null",
    "in", "primary", "key", "default", "references", "check", "integer",
    "text", "as",
}
# R103-4: functions the ticket texts state. CASE, SUBSTR, CAST, LIKE, UNION
# and PRAGMA are not among them.
ALLOWED_FUNCTIONS = {"length", "upper", "lower", "abs", "coalesce",
                     "count", "sum", "min", "max"}
# Statement forms the ticket texts state.
FORMS = {"select", "insert", "update", "delete", "create", "drop", "alter",
         "begin", "commit", "rollback", "explain", "show", "promote"}


def form_of(tokens):
    if not tokens or tokens[0][0] != "id":
        return ""
    first = tokens[0][1].lower()
    if first not in FORMS:
        return ""
    if first in ("begin", "commit", "rollback", "promote", "select"):
        return first
    second = tokens[1][1].lower() if len(tokens) > 1 and tokens[1][0] == "id" else ""
    if first == "insert":
        return first if second == "into" else ""
    if first == "update" or first == "delete":
        return first if (first == "update" or second == "from") else ""
    if first == "create":
        if second == "table":
            return first
        if second == "index":
            return first
        if second == "unique" and len(tokens) > 2 and tokens[2][1].lower() == "index":
            return first
        return ""
    if first == "drop":
        return first if second in ("table", "index") else ""
    if first == "alter":
        return first if second == "table" else ""
    if first == "explain":
        return first
    if first == "show":
        return first if second in ("stats", "role", "lsn", "repl") else ""
    return ""


def from_columns(tokens, schema, aliases):
    """The columns available to the statement's FROM/UPDATE/INSERT target."""
    cols = set()
    for table, alias in table_refs(tokens)[0]:
        t = table or aliases.get(alias or "")
        if t in schema:
            cols |= set(schema[t].keys())
    # An UPDATE/DELETE/INSERT target has no FROM keyword in the same place.
    for t in schema:
        if re.search(r"\b(update|into)\s+" + re.escape(t) + r"\b", tokens_sql(tokens), re.I):
            cols |= set(schema[t].keys())
    return cols


def tokens_sql(tokens):
    return " ".join(t[1] for t in tokens)


def resolve_names(tokens, schema, aliases, output_aliases):
    """Every identifier is a keyword, function, table, alias, column or
    alias declared in the statement; otherwise it is a violation."""
    known_tables = set(schema) | set(aliases)
    known_cols = set()
    for t in known_tables:
        if t in schema:
            known_cols |= set(schema[t].keys())
    known_cols |= set(output_aliases)
    # A CREATE/ALTER/DROP/INDEX statement declares its own names.
    declared_names = set()
    index_name_at = None
    for i, t in enumerate(tokens):
        if kw(t, "index") and i + 1 < len(tokens) and ident(tokens[i + 1]):
            index_name_at = i + 1
            declared_names.add(tokens[i + 1][1].lower())
        if kw(t, "on") and i + 1 < len(tokens) and ident(tokens[i + 1]):
            declared_names.add(tokens[i + 1][1].lower())
    for i, t in enumerate(tokens):
        if t[0] != "id":
            continue
        low = t[1].lower()
        if low in ALLOWED_KEYWORDS or low in ALLOWED_FUNCTIONS:
            continue
        if i == index_name_at:
            continue
        prev = tokens[i - 1] if i > 0 else None
        nxt = tokens[i + 1] if i + 1 < len(tokens) else None
        if prev == ("punc", "."):
            # A qualified column: the qualifier was checked separately; the
            # column must exist in the qualifier's table.
            q = tokens[i - 2][1].lower() if i > 1 and ident(tokens[i - 2]) else ""
            table = scoped_qualifier_table(q, tokens, i, schema)
            if table not in schema or low not in schema[table]:
                raise Violation(
                    "column",
                    "unknown column %s.%s" % (q, low),
                )
            continue
        if nxt == ("punc", "."):
            if low not in known_tables:
                raise Violation(
                    "alias",
                    "alias %r is used but not declared (ticket 8: every alias is in FROM)"
                    % low,
                )
            continue
        if low in known_tables or low in known_cols or low in declared_names:
            continue
        # A name introduced by AS (an output alias) is known from here on.
        if i > 0 and kw(tokens[i - 1], "as"):
            continue
        # The CREATE TABLE column names and the ALTER ADD COLUMN name are
        # introduced by their statement; the schema has them by now.
        if any(kw(x, "column") for x in tokens[:1]):
            continue
        raise Violation("column", "unknown name %r (not a table, alias or column)" % low)


def check_values(tokens, schema):
    """INSERT and UPDATE values agree with their column types."""
    kind = form_of(tokens)
    if kind == "insert":
        i = next((k for k, t in enumerate(tokens) if kw(t, "into")), None)
        if i is None or i + 1 >= len(tokens) or not ident(tokens[i + 1]):
            return
        table = tokens[i + 1][1].lower()
        cols = schema.get(table)
        if cols is None:
            return
        j = i + 2
        names = []
        if j < len(tokens) and tokens[j] == ("punc", "("):
            end = matching(tokens, j)
            names = [x[1].lower() for x in tokens[j + 1:end] if ident(x)]
            j = end + 1
        else:
            names = list(cols)
        if j >= len(tokens) or not kw(tokens[j], "values"):
            return
        j += 1
        while j < len(tokens) and tokens[j] == ("punc", "("):
            end = matching(tokens, j)
            vals = [v for v in top_level_commas(tokens[j + 1:end]) if v]
            if len(vals) != len(names):
                raise Violation(
                    "columns",
                    "INSERT has %d value(s) for %d column(s) (ticket 0)"
                    % (len(vals), len(names)),
                )
            for col, val in zip(names, vals):
                if not val:
                    continue
                t = type_of(val, len(val) - 1, schema, {})
                want = cols.get(col)
                if t and want and ((t in NUMERIC) != (want in NUMERIC)):
                    raise Violation(
                        "type",
                        "INSERT value %s is %s for column %s %s"
                        % (" ".join(x[1] for x in val), t, col, want),
                    )
            j = end + 1
            if j < len(tokens) and tokens[j] == ("punc", ","):
                j += 1
    elif kind == "update":
        i = next((k for k, t in enumerate(tokens) if kw(t, "set")), None)
        if i is None or i + 1 >= len(tokens):
            return
        table = tokens[1][1].lower() if len(tokens) > 1 else ""
        cols = schema.get(table)
        if cols is None:
            return
        end = next((k for k in range(i + 1, len(tokens)) if kw(tokens[k], "where")), len(tokens))
        for assign in top_level_commas(tokens[i + 1:end]):
            if len(assign) < 3 or not ident(assign[0]) or assign[1] != ("op", "="):
                continue
            col = assign[0][1].lower()
            t = type_of(assign, len(assign) - 1, schema, {})
            want = cols.get(col)
            if t and want and ((t in NUMERIC) != (want in NUMERIC)):
                raise Violation(
                    "type",
                    "UPDATE value for %s is %s, the column is %s" % (col, t, want),
                )


def check_function_args(tokens, schema, aliases):
    """Stated functions take the stated argument types (ticket 1/7)."""
    for i, t in enumerate(tokens):
        if t[0] != "id":
            continue
        name = t[1].lower()
        if name not in ALLOWED_FUNCTIONS:
            continue
        if i + 1 >= len(tokens) or tokens[i + 1] != ("punc", "("):
            continue
        end = matching(tokens, i + 1)
        args = [a for a in top_level_commas(tokens[i + 2:end]) if a]
        types = [type_of(a, len(a) - 1, schema, aliases) for a in args]
        if name in ("upper", "lower", "length"):
            for ty in types:
                if ty and ty != "text":
                    raise Violation(
                        "type",
                        "%s() of a %s expression (ticket 1 states %s of TEXT)"
                        % (name, ty, name),
                    )
        elif name in ("abs", "sum"):
            for ty in types:
                if ty and ty not in NUMERIC:
                    raise Violation(
                        "type",
                        "%s() of a %s expression (ticket 1 states %s of INTEGER)"
                        % (name, ty, name),
                    )
        elif name == "coalesce":
            seen = {ty for ty in types if ty}
            if len({ty in NUMERIC for ty in seen}) > 1:
                raise Violation(
                    "type",
                    "coalesce() mixes %s (ticket 1: never mix types)"
                    % ", ".join(sorted(seen)),
                )


def check_not_predicate(tokens, schema, aliases):
    """NOT takes a predicate, not a bare TEXT value (ticket 1)."""
    for i, t in enumerate(tokens):
        if not kw(t, "not") or i + 1 >= len(tokens):
            continue
        j = i + 1
        if tokens[j] == ("punc", "("):
            end = matching(tokens, j)
            inner = tokens[j + 1:end]
            operand = expr_type(inner, schema, aliases, (tokens, j + 1))
        else:
            inner = [tokens[j]]
            operand = type_of(tokens, j, schema, aliases)
        if any(
            x[0] == "op" and x[1] in ("=", "<>", "!=", "<", "<=", ">", ">=")
            for x in inner
        ) or any(
            kw(x, "and", "or", "is", "in", "exists", "not", "like", "between")
            for x in inner
        ):
            continue
        if operand == "text":
            raise Violation(
                "type",
                "NOT of a TEXT expression (ticket 1 states NOT of a predicate)",
            )


def check_limit(tokens):
    """LIMIT/OFFSET take an integer (ticket 2)."""
    for i, t in enumerate(tokens):
        if not kw(t, "limit", "offset"):
            continue
        if i + 1 >= len(tokens) or tokens[i + 1][0] != "num":
            raise Violation(
                "type",
                "%s takes an integer (ticket 2)" % t[1].upper(),
            )


def top_level_tokens(tokens):
    """The depth-0 tokens; a parenthesised group is one placeholder pair."""
    out = []
    depth = 0
    for t in tokens:
        if t == ("punc", "("):
            depth += 1
            if depth == 1:
                out.append(t)
            continue
        if t == ("punc", ")"):
            depth -= 1
            if depth == 0:
                out.append(t)
            continue
        if depth == 0:
            out.append(t)
    return out


def query_scopes(tokens):
    """R107 T1: this statement and every parenthesised SELECT, recursively.

    The ticket-8 join budget applies to each query's own FROM/JOIN list;
    a subquery's joins are not hidden by the outer scope.
    """
    yield top_level_tokens(tokens)
    for i, t in enumerate(tokens):
        if t == ("punc", "(") and i + 1 < len(tokens) and kw(tokens[i + 1], "select"):
            close = matching(tokens, i)
            yield from query_scopes(tokens[i + 1:close])


def scope_tables(tokens):
    """The tables named by the statement's own FROM/JOIN/UPDATE/INTO, in
    order and deduped."""
    tables = []
    refs, _comma = table_refs(top_level_tokens(tokens))
    for table, _alias in refs:
        if table and table not in tables:
            tables.append(table)
    return tables


def scope_aliases(tokens):
    """The aliases declared by the statement's own FROM/JOIN/UPDATE/INTO."""
    aliases = {}
    refs, _comma = table_refs(top_level_tokens(tokens))
    for table, alias in refs:
        if table and alias:
            aliases[alias] = table
    return aliases


def check_ambiguous(tokens, schema):
    """A bare column must belong to one table of the statement's scope."""
    scope = scope_tables(tokens)
    depth = 0
    for i, t in enumerate(tokens):
        if t == ("punc", "("):
            depth += 1
            continue
        if t == ("punc", ")"):
            depth -= 1
            continue
        if depth != 0 or t[0] != "id":
            continue
        low = t[1].lower()
        if low in ALLOWED_KEYWORDS or low in ALLOWED_FUNCTIONS:
            continue
        if i > 0 and tokens[i - 1] == ("punc", "."):
            continue
        if i + 1 < len(tokens) and tokens[i + 1] == ("punc", "."):
            continue
        owners = [table for table in scope if low in schema.get(table, {})]
        if len(owners) > 1:
            raise Violation(
                "column",
                "ambiguous column %r (ticket 8: name its table)" % low,
            )


def check_arithmetic(tokens, schema, aliases):
    for i, t in enumerate(tokens):
        if t[0] != "op" or t[1] not in "+-*/%":
            continue
        prev = tokens[i - 1] if i > 0 else None
        # A unary or select-list star has no left operand.
        if prev is None or prev[0] == "op" or prev in (("punc", "("), ("punc", ",")) or \
                (prev[0] == "id" and prev[1].lower() in ALLOWED_KEYWORDS):
            continue
        left = type_of(tokens, i - 1, schema, aliases)
        right = type_of(tokens, i + 1, schema, aliases)
        for side in (left, right):
            if side == "text":
                raise Violation(
                    "type",
                    "arithmetic on a TEXT operand (ticket 1: arithmetic is INTEGER)",
                )


def check_in_types(tokens, schema, aliases):
    for i, t in enumerate(tokens):
        if not kw(t, "in") or i + 1 >= len(tokens) or tokens[i + 1] != ("punc", "("):
            continue
        left = type_of(tokens, i - 1, schema, aliases)
        end = matching(tokens, i + 1)
        inner = tokens[i + 2:end]
        if inner and kw(inner[0], "select"):
            right = type_of(inner, 1, schema, aliases)
        else:
            right = None
            for val in top_level_commas(inner):
                if not val:
                    continue
                vt = type_of(val, len(val) - 1, schema, aliases)
                if vt:
                    right = vt
                    if left and ((left in NUMERIC) != (vt in NUMERIC)):
                        raise Violation(
                            "type",
                            "IN mixes %s and %s (ticket 1: never mix types)"
                            % (left, vt),
                        )
        if left and right and ((left in NUMERIC) != (right in NUMERIC)):
            raise Violation(
                "type",
                "IN mixes %s and %s (ticket 1: never mix types)" % (left, right),
            )


def check_statement(sql, passed, schema):
    tokens = lex(sql)
    if tokens is None:
        raise Violation("syntax", "the statement is not lexable: %r" % sql)
    form = form_of(tokens)
    if not form:
        raise Violation(
            "syntax",
            "statement form %r is not in the ticket texts" % (sql.strip()[:40]),
        )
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
        create_table(tokens, schema, passed)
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
    # R105 G3: ticket 8 states joins over two or three tables.
    # R107 T1: the budget is per query and counts references, not distinct
    # names, so a four-way self-join and a four-way join inside a subquery
    # are both over it.
    for scope in query_scopes(tokens):
        refs, _comma = table_refs(scope)
        n = sum(1 for table, _alias in refs if table)
        if n > 3:
            raise Violation(
                "syntax",
                "a join uses %d tables (ticket 8: two or three)" % n,
            )
    for table, _alias in _refs:
        if table and table not in schema and not is_create:
            raise Violation(
                "table",
                "table %r is used but not created (ticket 0: a table is declared)"
                % table,
            )
    output_aliases = set()
    for i, t in enumerate(tokens):
        if kw(t, "as") and i + 1 < len(tokens) and ident(tokens[i + 1]):
            output_aliases.add(tokens[i + 1][1].lower())
    # Object-defining statements (CREATE/ALTER/DROP) introduce names; the
    # DML forms resolve them.
    if form in ("select", "insert", "update", "delete", "explain"):
        resolve_names(tokens, schema, aliases, output_aliases)
        check_ambiguous(tokens, schema)
    check_types(tokens, schema, aliases)
    check_function_args(tokens, schema, aliases)
    check_not_predicate(tokens, schema, aliases)
    check_limit(tokens)
    check_in_types(tokens, schema, aliases)
    check_arithmetic(tokens, schema, aliases)
    check_values(tokens, schema)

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
                    # Replace in place: an INSERT without a column list
                    # depends on the declared order.
                    reordered = {}
                    for name, ty in cols.items():
                        reordered[new if name == old else name] = ty
                    cols.clear()
                    cols.update(reordered)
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
