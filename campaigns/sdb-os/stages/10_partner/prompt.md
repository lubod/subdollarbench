# Ticket 10 — A partner that dies

A program that waits for another one must not wait for ever. When a server ends
or is stopped, everybody who counted on it learns that at once, and a new server
can take over.

## This ticket's contract

When a program ends, by `exit` or by a signal, these get the result **-3** at once
and are ready again:

- every program whose `send` or `call` still waits to be taken by it;
- every program whose `call` it has taken and not answered;
- every program that waits in `receive` for this one by its number.

And:

- `receive(-1, ...)` goes on waiting: another program may still send.
- **A program that has ended is gone for messages**, even before its parent has
  waited for it with `wait4`: `send`, `call` and `receive` with its number give -3.
- **A number is never used twice** in one boot. An old number gives -3, although
  other programs have started since.
- `wait4` works as before: the parent still learns how the program ended.

## What the acceptance suite does

8 boots: five `run` 2 to 5 programs, three start 2 or 3 `together`. A program
does 2 to 4 of these: calls a server up to 6 times, where one call makes the
server end instead of answering, then waits for it, starts a new one and asks
again; sends to, calls or receives from a child that ends meanwhile, has ended,
or is long gone; lets 2 to 4 children wait for a server that ends; receives from
`-1` while one child ends and another sends later. Programs end by `exit` or with
signal 11, 4 or 5.

When done: create `/workspace/READY`.
