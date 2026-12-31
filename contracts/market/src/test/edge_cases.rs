use super::*;

#[test]
fn repo_below_blend_minimum_is_rejected() {
    let s = Setup::new(0_0400000, 100_000 * ONE);
    // The pool requires at least $1 of collateral.
    let terms = Terms { quantity: ONE / 2, ..s.terms() };
    assert!(s.market().try_open_repo(&s.borrower, &terms, &0).is_err());
    assert_eq!(s.balance(&s.treasury, &s.borrower), 20_000 * ONE);
}

#[test]
fn very_large_repo_works_and_overflow_is_rejected() {
    let s = Setup::new(0_0400000, 50_000_000 * ONE);
    let quantity = 20_000_000 * ONE;
    StellarAssetClient::new(&s.env, &s.treasury).mint(&s.borrower, &quantity);
    StellarAssetClient::new(&s.env, &s.usdc).mint(&s.borrower, &(1_000_000 * ONE));
    let id = s.market().open_repo(&s.borrower, &Terms { quantity, ..s.terms() }, &0);
    s.warp(s.market().get_repo(&id).maturity);
    s.market().repurchase(&id, &s.max_payment(&id));
    s.assert_position_empty(id);
    assert!(s.market().try_quote(&Terms { quantity: i128::MAX, ..s.terms() }).is_err());
}

#[test]
fn many_sizes_and_terms_close_cleanly() {
    let s = Setup::new(0_0400000, 100_000 * ONE);
    let mut now = START;
    for i in 1..=20i128 {
        let terms = Terms {
            quantity: 2 * ONE + i * 1_234_567_891 % (15_000 * ONE),
            haircut_bps: 500 + (i as u32 * 37) % 1_500,
            term: 1 + (i as u64 * 777_777) % (90 * DAY),
            ..s.terms()
        };
        let held = s.balance(&s.treasury, &s.borrower);
        let id = s.market().open_repo(&s.borrower, &terms, &0);
        let repo = s.market().get_repo(&id);
        now = repo.maturity.max(now);
        s.warp(now);
        assert_eq!(s.market().repurchase(&id, &s.max_payment(&id)), repo.repurchase_price);
        assert_eq!(s.balance(&s.treasury, &s.borrower), held);
        s.assert_position_empty(id);
    }
}

#[test]
fn many_open_repos_settle_independently() {
    let s = Setup::new(0_0400000, 100_000 * ONE);
    let terms = Terms { quantity: 1_000 * ONE, ..s.terms() };
    let ids: std::vec::Vec<u64> =
        (0..10).map(|_| s.market().open_repo(&s.borrower, &terms, &0)).collect();
    s.warp(START + terms.term);
    for id in ids.iter().step_by(2) {
        s.market().repurchase(id, &s.max_payment(id));
    }
    s.warp(START + terms.term + DAY);
    for id in ids.iter().skip(1).step_by(2) {
        s.market().settle_default(id, &s.buyer, &s.max_payment(id), &0);
    }
    for (i, id) in ids.iter().enumerate() {
        s.assert_position_empty(*id);
        let expected = if i % 2 == 0 { Status::Repurchased } else { Status::Defaulted };
        assert_eq!(s.market().get_repo(id).status, expected);
    }
    // Every treasury token is back with a user.
    assert_eq!(s.balance(&s.treasury, &s.borrower) + s.balance(&s.treasury, &s.buyer), 20_000 * ONE);
}

#[test]
fn lender_must_wait_for_lent_out_cash() {
    let s = Setup::new(0_0400000, 12_000 * ONE);
    let id = s.open();
    let withdraw = |amount: i128| {
        s.pool().try_submit(&s.lender, &s.lender, &s.lender, &vec![
            &s.env, Request { request_type: 1, address: s.usdc.clone(), amount },
        ]).is_ok()
    };
    assert!(!withdraw(12_000 * ONE));
    assert!(withdraw(500 * ONE));
    s.market().repurchase(&id, &s.max_payment(&id));
    assert!(withdraw(20_000 * ONE)); // capped at the lender's balance
    assert!(s.balance(&s.usdc, &s.lender) >= 12_000 * ONE - 1);
}

#[test]
fn default_worth_less_than_debt() {
    let s = Setup::new(0_0400000, 100_000 * ONE);
    let id = s.open();
    let repo = s.market().get_repo(&id);
    s.warp(repo.deadline);
    s.set_price(9_000_000); // $9,000 of collateral against about $9,532 of debt

    // The buyer can refuse a bad deal.
    assert_eq!(
        s.market().try_settle_default(&id, &s.buyer, &s.max_payment(&id), &(10_500 * ONE)),
        Err(Ok(Error::SlippageExceeded.into()))
    );
    // Accepting it gives them everything, and nothing beyond this repo's collateral.
    assert_eq!(s.market().settle_default(&id, &s.buyer, &s.max_payment(&id), &0), 10_000 * ONE);
    assert_eq!(s.balance(&s.treasury, &s.borrower), 10_000 * ONE);
    s.assert_position_empty(id);
}

#[test]
fn liquidated_repo_can_still_be_settled() {
    let s = Setup::new(0_0400000, 100_000 * ONE);
    let id = s.open();
    let repo = s.market().get_repo(&id);
    s.warp(repo.deadline);
    liquidate(&s, &repo, 100);
    assert_eq!(s.market().settle_default(&id, &s.buyer, &s.max_payment(&id), &0), 0);
    assert_eq!(s.balance(&s.usdc, &s.buyer), 50_000 * ONE);
    assert_eq!(s.balance(&s.treasury, &s.market), 0);
    s.assert_position_empty(id);
}

/// The collateral sells for less than the debt. Blend's backstop takes the loss.
#[test]
fn bad_debt_does_not_follow_the_borrower_or_market() {
    let s = Setup::new(0_0400000, 100_000 * ONE);
    let id = s.open();
    liquidate_at(&s, &s.market().get_repo(&id), 100, 8_000_000, 300);
    assert_eq!(s.market().get_debt(&id), 0);
    assert_eq!(s.market().repurchase(&id, &s.max_payment(&id)), 0);
    s.assert_position_empty(id);
}

#[test]
fn borrower_can_repurchase_without_a_working_oracle() {
    let s = Setup::new(0_0400000, 100_000 * ONE);
    let id = s.open();
    // Prices are now 30 days old.
    s.env.ledger().set_timestamp(s.market().get_repo(&id).maturity);
    s.market().repurchase(&id, &s.max_payment(&id));
    assert_eq!(s.balance(&s.treasury, &s.borrower), 20_000 * ONE);
}

#[test]
fn default_needs_a_fresh_price_and_the_buyers_signature() {
    let s = Setup::new(0_0400000, 100_000 * ONE);
    let id = s.open();
    let deadline = s.market().get_repo(&id).deadline;
    s.env.ledger().set_timestamp(deadline);
    assert_eq!(
        s.market().try_settle_default(&id, &s.buyer, &s.max_payment(&id), &0),
        Err(Ok(Error::InvalidPrice.into()))
    );
    s.warp(deadline);
    s.env.set_auths(&[]);
    assert!(s.market().try_settle_default(&id, &s.buyer, &s.max_payment(&id), &0).is_err());
    s.env.mock_all_auths();
    s.market().settle_default(&id, &s.buyer, &s.max_payment(&id), &0);
    assert_eq!(
        s.market().try_settle_default(&id, &s.buyer, &s.max_payment(&id), &0),
        Err(Ok(Error::NotActive.into()))
    );
}

#[test]
fn unknown_repo_is_rejected() {
    let s = Setup::new(0_0400000, 100_000 * ONE);
    assert!(s.market().try_get_repo(&99).is_err());
    assert_eq!(s.market().try_repurchase(&99, &0), Err(Ok(Error::UnknownRepo.into())));
}

/// The debt grows between signing and execution. Only the signed transfers are allowed here.
#[test]
fn signatures_stay_valid_while_the_debt_grows() {
    for default in [false, true] {
        let s = Setup::new(0_2000000, 100_000 * ONE); // Blend costs more than the repo rate
        let id = s.open();
        let repo = s.market().get_repo(&id);
        s.warp(if default { repo.deadline } else { repo.maturity });
        let signed_debt = s.market().get_debt(&id);
        assert!(signed_debt > repo.repurchase_price);
        let max = signed_debt + ONE;
        let payer = if default { &s.buyer } else { &s.borrower };
        StellarAssetClient::new(&s.env, &s.usdc).mint(payer, &(1_000 * ONE));
        let before = s.balance(&s.usdc, payer);

        s.warp(s.env.ledger().timestamp() + 60);
        let debt = s.market().get_debt(&id);
        assert!(debt > signed_debt && debt < max);

        let too_low = Err(Ok(Error::SlippageExceeded.into()));
        let transfer = [MockAuthInvoke {
            contract: &s.usdc,
            fn_name: "transfer",
            args: (payer, &s.market, max).into_val(&s.env),
            sub_invokes: &[],
        }];
        if default {
            assert_eq!(s.market().try_settle_default(&id, payer, &signed_debt, &0), too_low);
            s.market().mock_auths(&[MockAuth {
                address: payer,
                invoke: &MockAuthInvoke {
                    contract: &s.market,
                    fn_name: "settle_default",
                    args: (id, payer, max, 0i128).into_val(&s.env),
                    sub_invokes: &transfer,
                },
            }]).settle_default(&id, payer, &max, &0);
        } else {
            assert_eq!(s.market().try_repurchase(&id, &signed_debt), too_low);
            s.market().mock_auths(&[MockAuth {
                address: payer,
                invoke: &MockAuthInvoke {
                    contract: &s.market,
                    fn_name: "repurchase",
                    args: (id, max).into_val(&s.env),
                    sub_invokes: &transfer,
                },
            }]).repurchase(&id, &max);
        }
        assert_eq!(s.balance(&s.usdc, payer), before - debt); // the unused part came back
        s.assert_position_empty(id);
    }
}
