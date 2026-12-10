//! Talks to the real Globalping API. Run with:
//! `cargo test -p bail-remote --test live -- --ignored --nocapture`

use bail_remote::{Globalping, Ping};

#[tokio::test]
#[ignore = "uses the network and the hourly Globalping limit"]
async fn measures_one_one_one_one() {
    let gp = Globalping::new(None).unwrap();
    let me = gp.whereami().await.unwrap();
    println!("{me:?}");
    let outside = gp
        .measure("1.1.1.1".parse().unwrap(), Ping::Icmp, &me)
        .await;
    println!("neighbours: {:#?}", outside.neighbours);
    println!("optimal: {:#?}", outside.optimal);
    let optimal = outside.optimal.expect("datacenter probes in the country");
    assert!(optimal.summary.is_some());
}

#[tokio::test]
#[ignore = "uses the network"]
async fn finds_blizzard() {
    let gp = Globalping::new(None).unwrap();
    let n = gp
        .network_of("185.60.112.157".parse().unwrap())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(n.asn, 57976);
}
