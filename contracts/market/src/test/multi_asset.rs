use super::*;

fn terms(collateral: &Address, cash: &Address, quantity: i128, haircut_bps: u32) -> Terms {
    Terms { collateral: collateral.clone(), cash: cash.clone(), quantity, haircut_bps, term: 30 * DAY }
}

#[test]
fn every_pair_opens_and_closes() {
    let s = Setup::new(0_0400000, 100_000 * ONE);
    assert_eq!(s.market().get_pairs().len(), 7);
    let mut now = START;
    for pair in s.market().get_pairs().iter() {
        let quantity = s.balance(&pair.collateral, &s.borrower) / 4;
        let cash_before = s.balance(&pair.cash, &s.borrower);
        let t = terms(&pair.collateral, &pair.cash, quantity, pair.min_haircut_bps);
        let q = s.market().quote(&t);
        let id = s.market().open_repo(&s.borrower, &t, &q.principal);
        assert_eq!(s.balance(&pair.cash, &s.borrower), cash_before + q.principal);

        now += 30 * DAY;
        s.warp(now);
        assert_eq!(s.market().repurchase(&id, &s.max_payment(&id)), q.repurchase_price);
        assert_eq!(s.balance(&pair.collateral, &s.borrower), quantity * 4);
        s.assert_position_empty(id);
    }
}

#[test]
fn amounts_follow_exchange_rates_and_decimals() {
    let s = Setup::new(0_0400000, 100_000 * ONE);
    let principal = |c: &Address, cash: &Address, quantity, haircut| {
        s.market().quote(&terms(c, cash, quantity, haircut)).principal
    };
    // $10,000 of treasuries less 12% is $8,800, or 8,301.88 EURC at $1.06.
    let eur = principal(&s.treasury, &s.eurc, 10_000 * ONE, 1_200);
    assert!((eur - 83_018_867_924).abs() < 100_000, "{eur}");
    // 10,000 deJTRSY at $1.03, using 6 decimals.
    assert_eq!(principal(&s.dejtrsy, &s.usdc, 10_000_000_000, 500), 9_785 * ONE);
    // 200,000 CETES at $0.06 less 12%.
    assert_eq!(principal(&s.cetes, &s.usdc, 200_000 * ONE, 1_200), 10_560 * ONE);
}

#[test]
fn only_approved_pairs_and_haircuts_are_accepted() {
    let s = Setup::new(0_0400000, 100_000 * ONE);
    let m = s.market();
    for (collateral, cash) in [
        (&s.cetes, &s.eurc),    // listed in the pool, but not as a pair
        (&s.usdc, &s.eurc),     // stablecoins are not collateral
        (&s.treasury, &s.usdy), // treasuries are not cash
    ] {
        assert_eq!(
            m.try_quote(&terms(collateral, cash, ONE, 1_200)),
            Err(Ok(Error::UnsupportedPair.into()))
        );
    }
    // 5% is enough for dollars, not for euros.
    m.quote(&terms(&s.treasury, &s.usdc, 100 * ONE, 500));
    assert_eq!(
        m.try_quote(&terms(&s.treasury, &s.eurc, 100 * ONE, 500)),
        Err(Ok(Error::InvalidTerms.into()))
    );
}

#[test]
fn default_works_with_six_decimals_and_euros() {
    let s = Setup::new(0_0400000, 100_000 * ONE);
    let quantity = 10_000_000_000;
    let id = s.market().open_repo(&s.borrower, &terms(&s.dejtrsy, &s.eurc, quantity, 1_200), &0);
    let repo = s.market().get_repo(&id);
    s.warp(repo.deadline);
    let bought = s.market().settle_default(&id, &s.buyer, &s.max_payment(&id), &0);

    // The buyer receives 1% more than they paid, measured in dollars.
    let paid_usd = repo.repurchase_price * 106 / 100;
    let got_usd = bought * 10 * 103 / 100;
    assert!((got_usd - paid_usd * 101 / 100).abs() < ONE / 100, "{paid_usd} {got_usd}");
    assert_eq!(s.balance(&s.dejtrsy, &s.buyer), bought);
    assert_eq!(s.balance(&s.dejtrsy, &s.borrower), 20_000_000_000 - bought);
    assert_eq!(s.balance(&s.eurc, &s.buyer), 50_000 * ONE - repo.repurchase_price);
    assert_eq!(s.balance(&s.usdc, &s.buyer), 50_000 * ONE);
    s.assert_position_empty(id);
}

/// Borrowing euros against dollar bonds: the debt grows if the euro rises.
#[test]
fn a_rising_euro_can_cause_liquidation() {
    let s = Setup::new(0_0400000, 100_000 * ONE);
    let id = s.market().open_repo(&s.borrower, &terms(&s.treasury, &s.eurc, 10_000 * ONE, 1_200), &0);
    let position = s.market().get_repo(&id).position;
    let liquidate_at = |euro: i128| {
        MockOracleClient::new(&s.env, &s.oracle).set(&s.eurc, &euro);
        s.pool().try_new_auction(
            &0, &position, &vec![&s.env, s.eurc.clone()], &vec![&s.env, s.treasury.clone()], &100,
        ).is_ok()
    };
    assert!(!liquidate_at(1_1200000)); // up 6%: the 12% haircut absorbs it
    assert!(liquidate_at(1_1800000)); // up 11%: no longer safe
}

#[test]
fn stablecoins_have_separate_liquidity_and_reserves() {
    let s = Setup::new(0_1000000, 100_000 * ONE); // Blend charges more than the repo rate
    StellarAssetClient::new(&s.env, &s.usdc).mint(&s.market, &(500 * ONE));
    let t = terms(&s.treasury, &s.eurc, 10_000 * ONE, 1_200);
    let id = s.market().open_repo(&s.borrower, &t, &0);
    assert_eq!(s.balance(&s.usdc, &s.pool), 100_000 * ONE);
    s.warp(START + 30 * DAY);
    // The market's USDC cannot cover a gap in EURC.
    let debt = s.market().get_debt(&id);
    assert_eq!(s.market().repurchase(&id, &s.max_payment(&id)), debt);
    assert_eq!(s.balance(&s.usdc, &s.market), 500 * ONE);

    // Withdrawing all EURC stops euro repos but not dollar ones.
    s.pool().submit(&s.lender, &s.lender, &s.lender, &vec![
        &s.env, Request { request_type: 1, address: s.eurc.clone(), amount: 200_000 * ONE },
    ]);
    assert!(s.market().try_open_repo(&s.borrower, &t, &0).is_err());
    s.open();
}
