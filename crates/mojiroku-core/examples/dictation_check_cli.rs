//! Runs the app's check on cleaned dictations, for `eval/dictation/run.py`.
//!
//! Reads one `{"lang", "spoken", "cleaned"}` per line and writes the text the app would type.
use mojiroku_core::dictation::accept_cleaned;
use mojiroku_core::lang::Lang;

fn main() {
    for line in std::io::stdin().lines() {
        let case: serde_json::Value =
            serde_json::from_str(&line.expect("read stdin")).expect("one JSON object per line");
        let field = |name: &str| case[name].as_str().expect("a string");
        let lang = Lang::from_code(field("lang"));
        let accepted = accept_cleaned(field("spoken"), field("cleaned"), lang);
        println!("{}", serde_json::json!({ "accepted": accepted }));
    }
}
