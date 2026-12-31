//! A readable walkthrough. Run with `make demo`.
use super::*;
use std::{format, println, string::String as Text};

fn amount(v: i128) -> Text {
    let whole = std::format!("{}", v / ONE);
    let mut out = Text::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("{out}.{:02}", v % ONE / (ONE / 100))
}

fn balances(s: &Setup) {
    println!("    {:<12}{:>14}{:>14}", "", "USDC", "Treasuries");
    for (name, who) in [
        ("Borrower", &s.borrower), ("Buyer", &s.buyer), ("Blend pool", &s.pool), ("Market", &s.market),
    ] {
        println!(
            "    {name:<12}{:>14}{:>14}",
            amount(s.balance(&s.usdc, who)), amount(s.balance(&s.treasury, who))
        );
    }
}

fn start(title: &str) -> (Setup, u64, Repo) {
    println!("\n=== {title} ===");
    let s = Setup::new(0_0400000, 100_000 * ONE);
    println!("\n1. Lender deposits 100,000 USDC in Blend");
    balances(&s);
    let q = s.market().quote(&s.terms());
    println!("\n2. Borrower opens a 30-day repo: 10,000 treasuries, 5% haircut, 5% rate");
    println!("    Gets now: {} USDC. Buyback price: {} USDC", amount(q.principal), amount(q.repurchase_price));
    let id = s.open();
    balances(&s);
    let repo = s.market().get_repo(&id);
    (s, id, repo)
}

fn show_pairs() {
    println!("\n=== CHOOSE A PAIR ===\n");
    println!("10,000 of each token (200,000 CETES), 30 days, smallest allowed haircut:\n");
    println!("    {:<10}{:<8}{:>9}{:>14}{:>14}", "Bring", "Get", "Haircut", "Now", "Buy back");
    let s = Setup::new(0_0400000, 100_000 * ONE);
    for p in s.market().get_pairs().iter() {
        let (name, quantity) = match &p.collateral {
            c if *c == s.usdy => ("USDY", 10_000 * ONE),
            c if *c == s.dejtrsy => ("deJTRSY", 10_000_000_000),
            c if *c == s.cetes => ("CETES", 200_000 * ONE),
            _ => ("USTRY", 10_000 * ONE),
        };
        let q = s.market().quote(&Terms {
            collateral: p.collateral.clone(),
            cash: p.cash.clone(),
            quantity,
            haircut_bps: p.min_haircut_bps,
            term: 30 * DAY,
        });
        println!(
            "    {name:<10}{:<8}{:>8}%{:>14}{:>14}",
            if p.cash == s.usdc { "USDC" } else { "EURC" },
            p.min_haircut_bps / 100, amount(q.principal), amount(q.repurchase_price)
        );
    }
}

#[test]
fn demo() {
    show_pairs();
    let (s, id, repo) = start("BUYBACK");
    s.warp(repo.maturity);
    println!("\n3. Day 30: Blend is owed {} USDC", amount(s.market().get_debt(&id)));
    println!("   Borrower pays {} USDC and gets the treasuries back", amount(s.market().repurchase(&id, &s.max_payment(&id))));
    balances(&s);

    let (s, id, repo) = start("DEFAULT");
    s.warp(repo.deadline);
    let got = s.market().settle_default(&id, &s.buyer, &s.max_payment(&id), &0);
    println!("\n3. Day 31: borrower missed the deadline");
    println!("   Buyer pays {} USDC for {} treasuries", amount(repo.repurchase_price), amount(got));
    println!("   Borrower gets the other {} back", amount(repo.quantity - got));
    balances(&s);

    let (s, id, repo) = start("LIQUIDATION");
    liquidate(&s, &repo, 50);
    println!("\n3. Treasuries fall to $0.97: a keeper fills half of a Blend liquidation");
    println!("    Blend debt left: {} USDC", amount(s.market().get_debt(&id)));
    println!("\n4. Borrower pays {} USDC for what is left", amount(s.market().repurchase(&id, &s.max_payment(&id))));
    balances(&s);
    println!();
}
