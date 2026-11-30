use super::*;

/// R26 R23-7 acceptance: with a dollar budget and the 200 guard, the
/// first session gets the full guard, not the retired 50-turn checkpoint.
#[test]
fn r26_first_session_gets_the_full_guard_not_50() {
    assert_eq!(initial_turn_limit(TURN_GUARD), Some(200));
    assert_eq!(initial_turn_limit(50), Some(50));
    assert_eq!(initial_turn_limit(0), None);
}

/// R86 F1: 300 turns per $0.20 of a ticket's budget; the stage's own
/// limit is the floor.
#[test]
fn r86_f1_turns_scale_with_budget() {
    for (budget, want) in [(0.09, 200), (0.20, 300), (0.41, 615), (0.97, 1455)] {
        assert_eq!(ticket_turns(TURN_GUARD, budget), want, "budget {budget}");
    }
    // A lite ticket uses its own floor; a catch-up's budget is the pool
    // share (the campaign test checks that attempt). The rate is one.
    assert_eq!(ticket_turns(120, 0.20), 300);
    assert_eq!(ticket_turns(TURN_GUARD, 0.0), TURN_GUARD);
}

/// R26 R23-7 acceptance: a repair's turn bound is the guard remainder,
/// not the retired 25-turn cap.
#[test]
fn r26_repair_gets_the_guard_remainder_not_25() {
    assert_eq!(repair_turn_allowance(200, 50), TurnAllowance::Capped(150));
    assert_eq!(repair_turn_allowance(200, 199), TurnAllowance::Capped(1));
    assert_eq!(repair_turn_allowance(200, 200), TurnAllowance::Exhausted);
    assert_eq!(repair_turn_allowance(200, 240), TurnAllowance::Exhausted);
    assert_eq!(repair_turn_allowance(0, 50), TurnAllowance::Uncapped);
}

/// R26 R23-7 acceptance: dollars decide whether a repair runs. Above the
/// floor it runs with the money left; below it, it is skipped.
#[test]
fn r26_repair_runs_with_money_and_is_skipped_below_the_floor() {
    let (budget, cap) = repair_round_spend(0.99, 0.455, None).expect("money left");
    assert_eq!(budget, Some(0.99 - 0.455));
    assert_eq!(cap, None);

    let err = repair_round_spend(0.99, 0.98, None).expect_err("below the floor");
    assert!(err.contains("budget floor"), "{err}");
}

/// R93 G2: the first and repair sessions share one ticket deadline; a
/// repair with a minute or less left gets no session.
#[test]
fn r93_g2_one_deadline_per_ticket() {
    use std::time::{Duration, Instant};
    let now = Instant::now();
    let deadline = ticket_deadline(now, 2).expect("a 2 min ticket has a deadline");
    assert_eq!(remaining_session_seconds(deadline, now), Some(120));
    assert_eq!(
        remaining_session_seconds(deadline, now + Duration::from_secs(30)),
        Some(90)
    );
    assert_eq!(
        remaining_session_seconds(deadline, now + Duration::from_secs(90)),
        None,
        "30 s left is not a session"
    );
    assert_eq!(remaining_session_seconds(deadline, deadline), None);
    assert_eq!(
        remaining_session_seconds(deadline, deadline + Duration::from_secs(1)),
        None
    );
    assert!(ticket_deadline(now, 0).is_none());
}

/// R100 B6: a 10-minute verification (9 of them waiting for the lock)
/// after a 3-minute session of a 5-minute ticket leaves the repair its 2
/// minutes.
#[test]
fn r100_b6_lock_wait_keeps_repair() {
    let minutes = |m: u64| std::time::Duration::from_secs(60 * m);
    let start = std::time::Instant::now();
    let mut clock = TicketClock::start(ticket_deadline(start, 5));
    let graded_at = start + minutes(13);
    assert_eq!(clock.session_left(graded_at), None, "without the clock");
    clock.graded(540.0, 600.0);
    assert_eq!(clock.session_left(graded_at), Some(120));
}

/// R100 B6: the sessions together stay bounded: after 3 + 2 minutes of
/// sessions nothing is left, however long the gradings were.
#[test]
fn r100_b6_sessions_still_bounded() {
    let minutes = |m: u64| std::time::Duration::from_secs(60 * m);
    let start = std::time::Instant::now();
    let mut clock = TicketClock::start(ticket_deadline(start, 5));
    clock.graded(540.0, 600.0);
    let second_session_end = start + minutes(3 + 10 + 2);
    clock.graded(0.0, 60.0);
    assert_eq!(clock.session_left(second_session_end + minutes(1)), None);
    assert_eq!(TicketClock::start(None).session_left(start), None);
}

/// R100 B6: the phase wall's number is the lock wait only; the deadline
/// moves by the whole grading.
#[test]
fn r100_b6_successful_repair_wait_counted() {
    let start = std::time::Instant::now();
    let mut clock = TicketClock::start(Some(start));
    clock.graded(30.0, 100.0);
    clock.graded(12.5, 40.0);
    assert_eq!(clock.lock_wait_s, 42.5);
    assert_eq!(clock.grading_s, 140.0);
    assert_eq!(
        clock.deadline.unwrap() - start,
        std::time::Duration::from_secs(140)
    );
}
