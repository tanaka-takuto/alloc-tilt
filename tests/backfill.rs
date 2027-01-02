use alloc_tilt::*;
use serde_json::Value;
use std::{
    io::Write,
    process::{Command, Stdio},
};

#[test]
fn spreadsheet() {
    let p = preview_csv(
        "\u{feff}日付,株,円\r\n2020/2/29,\"¥1,234\",0\r\n2019-02-28,,100",
        &[],
        &[],
    )
    .unwrap();
    assert!(p.errors.is_empty());
    assert_eq!(p.days[0].total(), None);
    assert_eq!(p.days[1].total(), Some(1234));
    assert_eq!(p.days[1].values[1].yen, Some(0));
    for row in [
        "2021/2/29,0,0",
        "2020/2/29,1",
        "2020/2/29,0,-1",
        "2020/2/29,0,1.1",
        "2020/2/29,,",
        "2020/2/29,\"12,34\",0",
        "2020/2/29,\"1,0",
        "2020/2/29,1,9000000000000000",
        "2020/2/29,1,1\n2020-02-29,1,1",
        "9999-12-31,1,1",
    ] {
        assert!(
            !preview_csv(&format!("日付,株,円\n{row}"), &[], &[])
                .unwrap()
                .errors
                .is_empty(),
            "{row}"
        );
    }
    assert!(preview_csv("日付,A,Ａ\n2020/2/29,1,2", &[], &[]).is_err());
}

#[test]
fn invalid_rows_and_reserved_headers() {
    for name in [
        "合計（円）",
        "総資産額",
        "総合計",
        "Total (JPY)",
        "総資産合計",
        "資産総額（円）",
        "合計金額",
        "Total Assets",
        "総評価額",
        "合計（￥）",
        "資産合計【円】",
        "株式合計（円）",
        "評価額計",
        "総資産評価額",
        "合計（単位：円）",
        "Total Value [¥]",
        "Total (yen)",
        "total_assets",
        "資産合計額",
        "合計（円）：",
        "評価額合計金額",
        "総評価額（円）［参考］",
        "資産総額：円",
        "保有資産合計（時価）",
        "Assets Total",
        "【総評価額】",
        "【総評価額（円）】",
        "（総資産額）［参考］",
        "■総評価額■",
        "「資産総額」",
        "《Ｔｏｔａｌ　Ａｓｓｅｔｓ》",
        "【参考】総評価額（￥）",
        "保有資産（合計）",
        "保有資産総評価額",
        "合計_全体",
        "資産（Total）",
        "【Total】（USD）",
        "合計（画面表示用）",
        "合計 画面表示用",
        "合計画面表示用",
        "Total JPY（税引前）",
        "【Total JPY】税引前",
        "総評価額（画面表示用）",
    ] {
        let csv = format!("日付,株式,現金,{name}\n2024/1/1,100,200,300");
        let p = preview_csv(&csv, &[], &[]).unwrap();
        assert!(!p.errors.is_empty() && p.days.is_empty(), "{name}");
        let csv = format!("日付,資産名,評価額\n2024/1/1,現金,200\n2024/1/1,{name},200");
        let p = preview_csv(&csv, &[], &[]).unwrap();
        assert!(!p.errors.is_empty() && p.days.is_empty(), "{name}");
    }
    let p = preview_csv(
        "日付,円,Total Return,純金（円）,住宅積立計画\n2024/1/1,1,2,3,4",
        &[],
        &[],
    )
    .unwrap();
    assert!(p.errors.is_empty());
    assert_eq!(p.days[0].total(), Some(10));
    let p = preview_csv(
        "日付,資産名,評価額,商品名\n2002/1/1,株式,100,投信A\n2002/1/1,現金,200",
        &[],
        &[],
    )
    .unwrap();
    assert!(!p.errors.is_empty() && p.days.is_empty());
    for name in ["日付", "評価日", "Ｄａｔｅ"] {
        assert!(
            preview_csv(
                &format!("日付,{name},現金\n2024/1/1,20240101,100"),
                &[],
                &[]
            )
            .is_err()
        );
    }
    for csv in [
        "日付,株式,現金,債券\n2024/1/1,700,x,300",
        "日付,株式,現金,合計\n2024/1/1,700,300,1000",
    ] {
        let p = preview_csv(csv, &[], &[]).unwrap();
        assert!(!p.errors.is_empty() && p.days.is_empty());
    }
}

#[test]
fn aggregate_labels_keep_their_meaning_with_qualifiers() {
    for label in [
        "資産合計",
        "資産 合計",
        "資産合計額",
        "総資産計",
        "総資産残高",
        "保有資産合計評価金額",
        "総評価額",
        "総資産",
        "株式小計",
        "合 計",
        "資産総額",
        "Total Assets",
        "Total JPY",
        "JPY_Total",
        "JPY-Total",
        "資産_Total",
        "時価総額",
        "保有資産時価総額",
        "Portfolio_Total",
        "Portfolio-Total",
        "Total Market Value",
        "Total Stock Market Value",
        "Total International Assets",
        "Total U.S. Stock Holdings",
        "Total U.S. Stocks (JPY)",
        "Total U.S. Stocks",
        "Total U.S. Stocks + Cash",
        "Total World Bonds + Cash",
        "Total U.S. Stock Valuation",
        "Total International Stocks",
        "Total International Bonds",
        "Total US Stock + Cash",
        "Total World Bond + Cash",
        "Total World Bond (valuation)",
        "Total U.S. Stock Market + Cash",
        "Total U.S. Stock (JPY) + Bonds",
        "Total U.S. Stock (JPY) and Bonds",
        "Total U.S. Stock (and Bonds)",
        "Total U.S. Stock (JPY) (including Bonds)",
        "Total U.S. Stock (Bonds)",
        "Total U.S. Stock (JPY) (and REIT)",
        "Total U.S. Stock (plus Gold)",
        "Total U.S. Stock (all accounts)",
        "Total U.S. Stock (全口座)",
        "Total U.S. Stock（2口座）",
        "Total U.S. Stock（2つの口座）",
        "Total U.S. Stock（2証券口座）",
        "Total U.S. Stock（全2証券口座）",
        "Total U.S. Stock（保有銘柄数2）",
        "Total U.S. Stock（2つの銘柄）",
        "Total U.S. Stock（口座数：2）",
        "Total U.S. Stock（口座2つ）",
        "Total U.S. Stock（口座2件）",
        "Total U.S. Stock（口座2件分）",
        "Total U.S. Stock（口座2社分）",
        "Total U.S. Stock（口座2銘柄）",
        "Total U.S. Stock（銘柄2件）",
        "Total U.S. Stock（銘柄2社）",
        "Total U.S. Stock（口座1-2）",
        "Total U.S. Stock（口座1と2）",
        "Total U.S. Stock（口座A1・B2）",
        "Total U.S. Stock（口座1・Account 2）",
        "Total U.S. Stock（Account 1）（口座2）",
        "Total U.S. Stock（銘柄AAA・BBB）",
        "Total U.S. Stock（銘柄AAA）（BBB）",
        "Total U.S. Stock（全証券口座）",
        "Total U.S. Stock（全保有銘柄）",
        "Total U.S. Stock（NISA・特定口座）",
        "Total U.S. Stock（特定口座）（一般）",
        "Total U.S. Stock（国内各証券口座）",
        "Total U.S. Stock（国内両銀行口座）",
        "Total U.S. Stock（保有中の各証券口座）",
        "Total U.S. Stock（国内全証券口座）",
        "Total U.S. Stock（A証券とB証券口座）",
        "Total World Stock（三葉銀行と千代田銀行口座）",
        "Total World Stock（二行の銀行口座）",
        "Total U.S. Stock（二大証券口座）",
        "Total U.S. Stock（夫と妻の証券口座）",
        "Total U.S. Stock（AとBの銀行口座）",
        "Total U.S. Stock（国内三大銀行口座）",
        "Total U.S. Stock（上位五社証券口座）",
        "Total U.S. Stock（特定口座）（源泉徴収あり）・（源泉徴収なし）",
        "Total U.S. Stock（特定口座）（源泉徴収無）・（源泉徴収有）",
        "Total U.S. Stock（特定口座）（源泉徴収あり・なし）",
        "Total U.S. Stock（特定口座）（USD）（JPY）",
        "Total U.S. Stock（特定口座・USD・円）",
        "Total U.S. Stock（特定口座・S&P500・S&P400）",
        "Total U.S. Stock（S&P500・NASDAQ100）",
        "Total U.S. Stock（米ドル・円）",
        "Total U.S. Stock（円とUSD）",
        "Total U.S. Stock（USD JPY）",
        "Total U.S. Stock（あおばとひかり証券口座）",
        "Total U.S. Stock（特定口座）（S&P 500）（S&P400指数）",
        "Total U.S. Stock（特定口座・円・USD）",
        "Total U.S. Stock（特定口座・円・JPY）",
        "Total U.S. Stock（特定口座・円・円）",
        "Total U.S. Stock（特定口座・S&P500指数・S&P 400連動）",
        "Total U.S. Stock（特定口座）（2023年）（2024年）",
        "Total World Stock（二社の証券口座）",
        "Total World Stock（二行分の銀行口座）",
        "Total U.S. Stock（件数）",
        "Total U.S. Stock（社数）",
        "件数",
        "銘柄数",
        "社数",
        "口座数",
        "Total U.S. Stock（口座A・B・C）",
        "Total U.S. Stock（口座2 / 3）",
        "Total U.S. Stock（口座2）（3件分）",
        "Total U.S. Stock（口座×2）",
        "Total U.S. Stock（口座 x 2）",
        "Total U.S. Stock（銘柄数：2）",
        "Total U.S. Stock（銘柄1・2）",
        "Total U.S. Stock（口座1・2）（2024年）",
        "Total U.S. Stock（2か所の口座）",
        "Total U.S. Stock（二つの口座）",
        "Total U.S. Stock（2 brokerage accounts）",
        "Total U.S. Stock（口座A・B）",
        "Total U.S. Stock（2社分）",
        "Total U.S. Stock（2件分）",
        "Total U.S. Stock（複数口座）",
        "Total U.S. Stock（口座1）（口座2）",
        "Total U.S. Stock（口座1・口座2）",
        "Total U.S. Stock（口座1・2）",
        "Total U.S. Stock（口座1～3）",
        "Total U.S. Stock（口座1）（2）",
        "Total U.S. Stock（2）（口座）",
        "Total Return（Bond Fund）・（Stock Fund）",
        "Total Return（Bond Fund）（NISA）（Stock Fund）",
        "Total U.S. Stock（現金と配当金を含む）",
        "Total U.S. Stock（現金・配当金を含む）",
        "Total U.S. Stock（配当金と現金を含む）",
        "Total U.S. Stock（配当含む）（現金）",
        "Total U.S. Stock（現金）（配当金を含む）",
        "Total U.S. Stock（with現金）",
        "Total U.S. Stock（including現金）",
        "Total U.S. Stock（and金）",
        "Total U.S. Stock（配当含む）",
        "Total Return（現金・配当金を含む）",
        "Total Return（配当含む）（現金）",
        "Total U.S. Stock (ETFs&Preferred Shares)",
        "Total World Stock (US&Pacific)",
        "Total World Stock (US & Pacific)",
        "Total Return (Bond Fund & Stock Fund)",
        "Total U.S. Stock (ETFs & Preferred Shares)",
        "Total U.S. Stock (ETFs&P)",
        "Total U.S. Stock (S&Preferred Shares)",
        "Total U.S. Stock (S&P 500 & Gold)",
        "Total U.S. Stock (S&P500+Gold)",
        "Total U.S. Stock (S&P 500) (ETFs&Preferred Shares)",
        "米国株（全口座合算）",
        "建設計（全２銘柄）",
        "建設計",
        "建設計（全社）",
        "Total U.S. Stock (JPY) & Bonds",
        "Total World Bond (USD) + Stocks",
        "Total Stock Market (total)",
        "Total Stocks",
        "Total Return – Total",
        "Investment Total",
        "計JPY",
        "米国株：計2銘柄",
        "米国株：計JPY",
        "米国株／計2銘柄",
        "米国株計2銘柄",
        "米国株計JPY",
        "米国株計",
        "投資信託計",
        "従業員持株会計2銘柄",
        "建設計2銘柄",
        "従業員持株会計",
        "持株会計JPY",
        "有価証券計",
        "NISA計",
        "NISA口座A計",
        "新興国ETF計",
        "国内REIT計",
        "米国株_計３件",
        "全口座：計JPY",
        "全口座／計JPY",
        "全口座・計円",
        "口座A｜計USD",
        "取引先：計２銘柄",
        "計（円）",
        "計円",
        "JPY計",
        "計",
        "TOTAL",
        "Total (USD)",
        "合計",
        "総合計",
        "資産計",
    ] {
        for separator in [" ", "　", "_", "-", "・", "：", ""] {
            for note in [
                "円換算",
                "税引前",
                "（円）",
                "（画面表示用）",
                "画面表示用",
                "（比較用）",
                "（別途集計）",
                "（別掲）",
                "（別口座含む）",
                "（順次更新）",
                "（上位口座含む）",
                "",
            ] {
                let name = format!("{label}{separator}{note}");
                for csv in [
                    format!("日付,株式,現金,{name}\n2024/1/1,100,200,300"),
                    format!(
                        "日付,資産名,評価額\n2024/1/1,株式,100\n2024/1/1,現金,200\n2024/1/1,{name},300"
                    ),
                ] {
                    let p = preview_csv(&csv, &[], &[]).unwrap();
                    assert!(!p.errors.is_empty() && p.days.is_empty(), "{name}");
                }
            }
        }
    }
}

#[test]
fn fund_annotations_cannot_list_multiple_assets() {
    for funds in [
        ["Bond Fund", "Stock Fund", "REIT Fund", "Equities Fund"],
        ["NISA", "特定", "一般", "iDeCo"],
    ] {
        for first in funds {
            for second in funds {
                for sep in ["/", "・", "、", " ", ""] {
                    let name = format!("Total Return ({first}){sep}({second})");
                    for csv in [
                        format!("日付,株式,現金,{name}\n2024/1/1,100,200,300"),
                        format!(
                            "日付,資産名,評価額\n2024/1/1,株式,100\n2024/1/1,現金,200\n2024/1/1,{name},300"
                        ),
                    ] {
                        let p = preview_csv(&csv, &[], &[]).unwrap();
                        assert!(!p.errors.is_empty() && p.days.is_empty(), "{name}");
                    }
                }
            }
        }
    }
}

#[test]
fn totals_match_named_components_on_the_same_day() {
    for (first, second, note) in [
        ("さくら", "あおば", "さくらとあおば銀行口座"),
        ("さくら", "あおば", "さくらとあおばをあわせた銀行口座"),
        ("あおば銀行口座", "みどり銀行口座", "あおばとみどり銀行口座"),
        ("あおば証券口座", "ひかり証券口座", "あおばとひかり証券口座"),
        ("Alpha", "Beta", "Alpha / Beta"),
        ("SPY（特定口座）", "SPLG（一般口座）", "SPY・SPLG"),
        ("SPY (NISA)", "SPLG (iDeCo)", "SPY・SPLG"),
        ("SPY", "SPLG", "SPY / SPLG）（JPY"),
    ] {
        let name = format!("Total U.S. Stock（{note}）");
        for csv in [
            format!("日付,{name},{first},{second},他\n2024/1/1,300,100,200,50"),
            format!(
                "日付,資産名,評価額\n2024/1/1,{first},100\n2024/1/1,{name},300\n2024/1/1,{second},200"
            ),
        ] {
            let p = preview_csv(&csv, &[], &[]).unwrap();
            assert!(!p.errors.is_empty() && p.days.is_empty(), "{name}");
        }
    }
    for (first, second, extra) in [
        ("金ETF", "銀ETF", "金"),
        ("金鉱株", "石油株", "金"),
        ("金 ETF", "銀 ETF", "金"),
        ("金・銀", "石油株", "銀"),
        ("金ETF", "銀ETF", "ETF"),
    ] {
        let name = format!("Total Market（{first}・{second}）");
        for csv in [
            format!("日付,{name},{extra},{first},{second}\n2024/1/1,300,50,100,200"),
            format!(
                "日付,資産名,評価額\n2024/1/1,{extra},50\n2024/1/1,{first},100\n2024/1/1,{name},300\n2024/1/1,{second},200"
            ),
        ] {
            let p = preview_csv(&csv, &[], &[]).unwrap();
            assert!(!p.errors.is_empty() && p.days.is_empty(), "{csv}");
        }
    }
    for csv in [
        "日付,円,USD,Total Stock Market ETF（円山銀行口座・USD）\n2024/1/1,100,200,300",
        "日付,現金,株式,Total Return (S&P 500) (SPY)\n2024/1/1,100,200,300",
        "日付,現金,株式,Total Stock Market ETF（ひとみ銀行口座）\n2024/1/1,100,200,300",
        "日付,現金,株式,Total Stock Market ETF（みなとみらい銀行口座）\n2024/1/1,100,200,300",
        "日付,NISA（国内株）,NISA（米国株）,Total Stock Market ETF（NISA）\n2024/1/1,100,490,10",
        "日付,NISA（国内株）,NISA（米国株）,Total Stock Market ETF（NISA）\n2024/1/1,100,200,300",
        "日付,SPY（口座1）,SPY（口座2）,Total Return (S&P 500) (SPY)\n2024/1/1,100,200,300",
        "日付,SPY（口座1）,SPY（口座2）,Total Return (S&P 500) (SPY)\n2024/1/1,100,490,10",
    ] {
        let p = preview_csv(csv, &[], &[]).unwrap();
        assert!(p.errors.is_empty(), "{csv}");
        assert_eq!(p.days[0].total(), Some(600));
    }
}

#[test]
fn subtotals_include_all_accounts_regardless_of_order() {
    for (a, b) in [
        ("SPY（本人）", "SPY（配偶者）"),
        ("SPY（A社）", "SPY（B社）"),
    ] {
        let name = format!("Total U.S. Stock（{a}・{b}）");
        for csv in [
            format!("日付,{a},{b},{name}\n2024/1/1,100,200,300"),
            format!("日付,資産名,評価額\n2024/1/1,{a},100\n2024/1/1,{b},200\n2024/1/1,{name},300"),
        ] {
            let p = preview_csv(&csv, &[], &[]).unwrap();
            assert!(!p.errors.is_empty() && p.days.is_empty(), "{csv}");
        }
    }
    for (a, b) in [
        ("SPY（特定口座）", "SPY（NISA）"),
        ("SPY（NISA）", "SPY（特定口座）"),
        ("SPY", "SPY（NISA）"),
    ] {
        for total in [350, 150, 250] {
            let name = "Total U.S. Stock（SPY・SPLG）";
            for csv in [
                format!("日付,{a},{b},SPLG（一般口座）,{name}\n2024/1/1,100,200,50,{total}"),
                format!(
                    "日付,資産名,評価額\n2024/1/1,{a},100\n2024/1/1,{b},200\n2024/1/1,SPLG（一般口座）,50\n2024/1/1,{name},{total}"
                ),
            ] {
                let p = preview_csv(&csv, &[], &[]).unwrap();
                assert!(!p.errors.is_empty() && p.days.is_empty(), "{csv}");
            }
        }
    }
    let csv = "日付,あおば証券口座1,ひかり証券口座2,現金,Total U.S. Stock（あおばとひかり証券口座）\n2024/1/1,100,200,50,300";
    let p = preview_csv(csv, &[], &[]).unwrap();
    assert!(!p.errors.is_empty() && p.days.is_empty());
}

#[test]
fn currency_note_does_not_hide_a_subtotal() {
    let normal = "日付,NISA（国内株）,NISA（米国株）,JPY,Total Stock Market ETF（NISA）（JPY）\n2021/1/1,100,200,50,170";
    let p = preview_csv(normal, &[], &[]).unwrap();
    assert!(p.errors.is_empty());
    assert_eq!(p.days[0].total(), Some(520));
    for sep in [" ", "・", "-", "/", "_", "　", "：", "（", ""] {
        let csv = format!(
            "日付,SPY（あおば銀行）,SPLG（みどり銀行{sep}NISA）,現金,Total_US_Stock（あおばとみどり銀行口座）\n2021/1/1,100,200,50,300"
        );
        let p = preview_csv(&csv, &[], &[]).unwrap();
        assert!(!p.errors.is_empty() && p.days.is_empty(), "{csv}");
    }
    for parts in [
        ["SPY", "SPLG", "JPY"],
        ["SPY", "JPY", "SPLG"],
        ["SPLG", "SPY", "JPY"],
        ["SPLG", "JPY", "SPY"],
        ["JPY", "SPY", "SPLG"],
        ["JPY", "SPLG", "SPY"],
    ] {
        for sep in ["・", "）・（", "）（", " / ", "） / （"] {
            let label = format!("Total U.S. Stock（{}）", parts.join(sep));
            for csv in [
                format!("日付,SPY,SPLG,JPY,{label}\n2021/1/1,100,200,50,300"),
                format!(
                    "日付,資産名,評価額\n2021/1/1,SPY,100\n2021/1/1,SPLG,200\n2021/1/1,JPY,50\n2021/1/1,{label},300"
                ),
            ] {
                let p = preview_csv(&csv, &[], &[]).unwrap();
                assert!(!p.errors.is_empty() && p.days.is_empty(), "{csv}");
            }
        }
    }
    for csv in [
        "日付,SPY,SPLG,JPY,Total U.S. Stock（SPY）（SPLG）（単位：JPY）\n2021/1/1,100,200,50,300",
        "日付,SPY（あおば銀行）,SPLG（みどり銀行）,Total_US_Stock（あおばとみどり銀行口座）\n2021/1/1,100,200,300",
        "日付,SPY（あおば銀行）,SPLG（みどり銀行）,現金,Total_US_Stock（あおばとみどり銀行口座）\n2021/1/1,100,200,50,300",
        "日付,SPY（NISA）,SPY（特定）,Total U.S. Stock（SPY・全保有分）\n2021/1/1,100,200,300",
        "日付,SPY（NISA）,SPY（特定）,S&P500（NISA）,Total U.S. Stock（SPY・S&P500）（NISA）\n2021/1/1,100,200,50,150",
        "日付,SPY（NISA）,SPY（特定口座）,S&P500,JPY,Total U.S. Stock（SPY・S&P500・JPY）\n2021/1/1,50,100,200,25,350",
        "日付,SPY,S&P500,JPY,Total U.S. Stock（SPY・S&P500・JPY）\n2021/1/1,100,200,50,300",
        "日付,SPY,SPLG,EUR,Total U.S. Stock（SPY・SPLG・EUR）\n2021/1/1,100,200,50,300",
        "日付,SPY,SPLG,日本円,Total U.S. Stock（SPY・SPLG・日本円）\n2021/1/1,100,200,50,300",
        "日付,あおば証券・特定,ひかり証券・一般,現金,Total U.S. Stock（あおばとひかり証券口座）\n2021/1/1,100,200,50,300",
        "日付,SPY,SPLG,Total U.S. Stock (SPY / SPLG)\n2021/1/1,100,0,100",
        "日付,SPY,SPLG,Total U.S. Stock（SPYおよびSPLG）\n2021/1/1,100,200,300",
        "日付,SPY,SPLG,Total U.S. Stock（SPY及びSPLG）\n2021/1/1,100,200,300",
        "日付,SPY,SPLG,Total U.S. Stock（SPYならびにSPLG）\n2021/1/1,100,200,300",
        "日付,SPY,SPLG,JPY,Total U.S. Stock（SPY）（SPLG）（JPY）\n2021/1/1,100,200,50,300",
        "日付,SPY,SPLG,JPY,Total U.S. Stock（SPY）（SPLG）（JPY）\n2021/1/1,100,200,50,350",
        "日付,SPY,SPLG,JPY,Total U.S. Stock (SPY / SPLG) (JPY)\n2021/1/1,100,200,50,300",
        "日付,SPY,SPLG,JPY,Total U.S. Stock (JPY) (SPY / SPLG)\n2021/1/1,100,200,50,300",
        "日付,資産名,評価額\n2021/1/1,SPY,100\n2021/1/1,SPLG,200\n2021/1/1,Total U.S. Stock (SPY / SPLG) (JPY),300\n2021/1/2,JPY,50",
    ] {
        let p = preview_csv(csv, &[], &[]).unwrap();
        assert!(
            !p.errors.is_empty() && p.days.iter().all(|d| d.date != "2021-01-01"),
            "{csv}"
        );
    }
}

#[test]
fn market_cap_weighting_is_not_an_aggregate() {
    for name in [
        "全世界株式（時価総額加重）",
        "全世界株式（時価総額加重）（NISA）",
        "全世界株式（NISA）（時価総額加重）",
        "時価総額加重インデックス（為替ヘッジなし）",
        "時価総額加重インデックス（国内株式）",
        "時価総額（加重平均）（NISA）",
        "時価総額加重インデックス",
        "総合計画ファンド",
        "時価総額 加重インデックス",
        "Total Stock Market",
        "Total_Stock_Market",
        "Total-Stock-Market",
        "Total Return",
        "S&P Total Return",
        "Total Return (S&P 500)",
        "Total Return (S&P500)",
        "Total Return (S&P500連動)",
        "Total Return (S&P500指数)",
        "Total Return (S&P 500) (SPY)",
        "Total Stock Market ETF（口座SP1・S&P500）",
        "Total Stock Market ETF（円山銀行口座・USD）",
        "Total Return（配当金含む）（NISA）",
        "Total Return（配当を含む）",
        "Total Return (Bond Fund)",
        "Total Return (Bond Fund) (NISA)",
        "Total Return (Stock Fund)",
        "Total Return (配当含む)",
        "Total Return (配当込み)",
        "Total Return (S&P500・NISA口座)",
        "Total Return (S&P500) (口座A)",
        "Total Return (口座A) (S&P500)",
        "Total Stock Market ETF（口座1）",
        "Total Stock Market ETF（口座12）",
        "Total Stock Market ETF（口座1）（2024年）",
        "Total Stock Market ETF（2024年）（口座1）",
        "Total Stock Market ETF（口座1）（S&P500）",
        "Total Stock Market ETF（口座A）",
        "Total Stock Market ETF（口座A1）",
        "Total Stock Market ETF（口座B12）",
        "Total Stock Market ETF（口座番号12）",
        "Total Stock Market ETF（口座No.1）",
        "Total Stock Market ETF（口座番号：123）",
        "Total Stock Market ETF（架空三葉証券口座）",
        "Total Return（三葉銀行口座）",
        "Total Return（口座A）（配当金込み）",
        "Total Stock Market ETF（つみたてNISA口座）",
        "Total Stock Market ETF（特定口座）（源泉徴収あり）",
        "Total Stock Market ETF（特定口座）（源泉徴収なし）",
        "Total Stock Market ETF（特定口座・源泉徴収あり）",
        "Total Stock Market ETF（源泉徴収あり・特定口座）",
        "Total Stock Market ETF（みなと銀行口座）",
        "Total Stock Market ETF（みなとみらい銀行口座）",
        "Total Stock Market ETF（ひとみ銀行口座）",
        "Total Stock Market ETF（特定口座・USD・円換算）",
        "Total Stock Market ETF（特定口座・S&P 500・円換算）",
        "Total Stock Market ETF（銘柄AAA）",
        "Total Stock Market ETF（Account 2）",
        "Total Stock Market ETF（口座A1）（2024年）",
        "Total Return (配当金を含む)",
        "Total Return (S&P 500) (NISA)",
        "Total Stock Market (VTI)",
        "家計用預金",
        "家計簿用現金",
        "架空 Total Return Fund Class A",
        "架空 Total Return Fund Class I",
        "架空 Total Return Fund Class R6",
        "Total World Stock Index Fund Class A",
        "米国株：計量投資ファンド",
        "Total Bond Market",
        "Total International Stock",
        "Total World Stock",
        "Total World Bond",
        "Total US Stock Market",
        "Total U.S. Stock Market",
        "Total U.S. Bond Market",
        "Total International Bond Market",
        "Vanguard Total U.S. Stock Market ETF",
        "Total U.S. Bond Market Index Fund (NISA)",
        "TotalEnergies",
        "時計",
        "時計（円）",
        "腕時計（円）",
        "資産設計2050",
        "資産設計（JPY）",
        "計画積立",
        "計量投資ファンド",
        "時価総額上位銘柄ファンド",
        "日本株（時価総額上位10社）",
        "日本株（時価総額比）",
        "日本株（時価総額比率）",
        "時価総額加重平均型インデックス",
        "時価総額加重型投信",
        "時価総額指数連動型",
        "時価総額（加重平均）",
        "時価総額【上位10銘柄】",
        "日本株（時価総額ウェイト）",
        "米国株（時価総額下位）",
        "資産計画ファンド",
    ] {
        for csv in [
            format!("日付,{name},現金\n2024/1/1,100,200"),
            format!("日付,資産名,評価額\n2024/1/1,{name},100\n2024/1/1,現金,200"),
        ] {
            let p = preview_csv(&csv, &[], &[]).unwrap();
            assert!(p.errors.is_empty(), "{name}");
            assert_eq!(p.days[0].total(), Some(300));
        }
    }
}

#[test]
fn atomic_import() {
    let home = tempfile::tempdir().unwrap();
    let run = |args: &[&str], input: &str, ok: bool| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_alloc-tilt"))
            .env("HOME", home.path())
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        let o = child.wait_with_output().unwrap();
        assert_eq!(o.status.success(), ok, "{o:?}");
        serde_json::from_slice::<Value>(if ok { &o.stdout } else { &o.stderr }).unwrap()
    };
    let csv = "日付,資産名,評価額,商品名\n2020/1/1,株,0,\"A,B\"\n2020/1/1,円,10,\n2010/1/1,円,0,";
    let p = run(&["backfill"], csv, true);
    let token = p["confirmation"].as_str().unwrap();
    run(&["backfill", token], &csv.replace("10,", "20,"), false);
    run(
        &["backfill", token],
        &format!("{csv}\n2001/2/3,円,x,"),
        false,
    );
    assert_eq!(run(&["history"], "", true), serde_json::json!([]));
    run(&["backfill", token], csv, true);
    run(&["backfill", token], csv, false);
    assert!(run(&["backfill"], csv, true)["confirmation"].is_null());
    let rows = run(&["history"], "", true);
    assert_eq!(rows.as_array().unwrap().len(), 2);
    assert!(rows[0]["total"].is_null());
    assert_eq!(rows[0]["values"][0]["yen"], 0);
    assert_eq!(rows[1]["values"][0]["product"], "A,B");
    assert_eq!(rows[1]["total"], 10);
    run(&["show"], "", false);
}
