//! R103 E1: the contract checker's test harness.
//!
//! The checker itself is `scripts/contract-check.py`, written from the
//! ticket texts (`campaigns/sdb-sql/stages/*/prompt.md`), not from the
//! generator: it checks that every table and alias is declared, a table
//! has 2-6 columns, no comparison mixes TEXT with a number, `length`
//! takes TEXT, and only passed tickets' syntax appears. The fast gate
//! runs it over 100k generated statements and every scenario's SQL; the
//! audit tool (round 103 E4) runs it over a failed round's repro.

#[cfg(test)]
mod tests;
