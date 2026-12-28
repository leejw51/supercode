use anyhow::{Result, ensure};
use std::{fs, path::Path};

pub const TASK: &str = "Update the retail quote pipeline to support optional discount_bps. Inspect retail/ and verify.sh. Edit only retail/parse.py, retail/price.py and retail/receipt.py. parse_order must return (cents, bps), default bps to 0 and raise ValueError for non-int (including bool) or outside 0..10000. total(cents,bps) returns final discounted cents rounded half up using integer math. receipt(order) must use both and return {'total': final_cents}. No installs or network. Use Bash phase edit then separately phase verify: bash verify.sh. Finish on PASS.";
pub const PROBE: &str = r#"python3 -B - <<'PY'
from retail.parse import parse_order
from retail.price import total
from retail.receipt import receipt
for c in [0,1,3,99,12345678901234567]:
    assert parse_order({'cents':c}) == (c,0)
    assert receipt({'cents':c}) == {'total':c}
    for b in range(0,10001,250):
        order = {'cents':c,'discount_bps':b}
        assert parse_order(order) == (c,b)
        value = total(c,b)
        assert receipt(order) == {'total':value}
        print(value)
for bad in [-1,10001,False,True,1.5,'2',None]:
    try: parse_order({'cents':10,'discount_bps':bad})
    except ValueError: continue
    raise AssertionError('invalid discount accepted')
PY"#;

const EDITABLE: [&str; 3] = ["retail/parse.py", "retail/price.py", "retail/receipt.py"];
fn fixture() -> Vec<(String, String)> {
    let mut files = vec![
        ("retail/parse.py".into(), "def parse_order(order):\n    return order['cents']\n".into()),
        ("retail/price.py".into(), "def total(cents):\n    return cents\n".into()),
        ("retail/receipt.py".into(), "from .parse import parse_order\nfrom .price import total\n\ndef receipt(order):\n    return {'total': total(parse_order(order))}\n".into()),
        ("verify.sh".into(), r#"set -eu
python3 -B - <<'PY'
from retail.receipt import receipt
assert receipt({'cents':99}) == {'total':99}
assert receipt({'cents':99,'discount_bps':5000}) == {'total':50}, 'discount missing'
print('PASS')
PY
"#.into()),
    ];
    for i in 1..=256 {
        let dir = format!("partners/p{i:03}");
        files.push((
            format!("{dir}/config.py"),
            format!("RATE = {}\nFLOOR = {}\n", i * 3, i % 31),
        ));
        files.push((format!("{dir}/price.py"),"from .config import RATE, FLOOR\n\ndef total(cents):\n    return cents + max(FLOOR, cents * RATE // 10000)\n".into()));
        files.push((format!("{dir}/receipt.py"),format!("from .price import total\n\ndef receipt(order):\n    return {{'partner': {i}, 'total': total(order['cents'])}}\n")));
        files.push((
            format!("{dir}/test_price.py"),
            format!(
                "from .price import total\n\ndef test_total():\n    assert total(10000) == {}\n",
                10000 + i * 3
            ),
        ));
    }
    files
}

pub fn seed(root: &Path) -> Result<()> {
    for (name, data) in fixture() {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, data)?;
    }
    Ok(())
}

pub fn check(root: &Path, output: &str) -> Result<()> {
    let expected: Vec<_> = [0_i128, 1, 3, 99, 12345678901234567]
        .into_iter()
        .flat_map(|c| (0..=40).map(move |i| ((c * (40 - i) + 20) / 40).to_string()))
        .collect();
    ensure!(
        output
            .trim()
            .lines()
            .eq(expected.iter().map(String::as_str)),
        "Wrong quote totals"
    );
    let files = fixture();
    for (name, data) in &files {
        let path = root.join(name);
        ensure!(
            path.canonicalize()? == path && path.symlink_metadata()?.is_file(),
            "Unexpected link"
        );
        ensure!(
            (fs::read_to_string(path)? != *data) == EDITABLE.contains(&name.as_str()),
            "Unexpected change set"
        );
    }
    println!(
        "Stage: 205 totals, 5 defaults, 7 invalid inputs, 3 edits, {} originals preserved",
        files.len() - 3
    );
    Ok(())
}

#[test]
fn oracle_rejects_wrong_rounding_and_unrelated_changes() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    seed(&root)?;
    for name in EDITABLE {
        fs::write(root.join(name), "# edited")?;
    }
    let mut lines = Vec::new();
    for cents in [0_i128, 1, 3, 99, 12345678901234567] {
        for bps in (0..=10000).step_by(250) {
            let amount = cents * (10000 - bps);
            lines.push((amount / 10000 + i128::from(amount % 10000 >= 5000)).to_string());
        }
    }
    let correct = lines.join("\n");
    check(&root, &correct)?;
    lines[41 + 20] = "0".into();
    assert!(check(&root, &lines.join("\n")).is_err());
    fs::write(root.join("partners/p128/config.py"), "")?;
    assert!(check(&root, &correct).is_err());
    Ok(())
}
