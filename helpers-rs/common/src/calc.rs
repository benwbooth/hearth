//! A calculator in process (CLAUDE.md: no qalc): fend-core, with currency
//! rates from the European Central Bank's daily feed (cached for a day).
//! Results as qalc -t printed them: the value with its unit, at most four
//! decimals, no "approx.".

use std::sync::OnceLock;

fn rates() -> &'static std::collections::HashMap<String, f64> {
    static R: OnceLock<std::collections::HashMap<String, f64>> = OnceLock::new();
    R.get_or_init(|| {
        let cache = crate::cache_home().join("hearth/ecb-rates.xml");
        let fresh = std::fs::metadata(&cache).and_then(|m| m.modified()).ok()
            .and_then(|t| t.elapsed().ok()).is_some_and(|a| a.as_secs() < 86400);
        if !fresh {
            let agent: ureq::Agent = ureq::Agent::config_builder()
                .timeout_global(Some(std::time::Duration::from_secs(3))).build().into();
            if let Ok(body) = agent.get("https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml").call()
                .and_then(|mut r| r.body_mut().read_to_string()) {
                let _ = std::fs::create_dir_all(cache.parent().unwrap());
                let _ = std::fs::write(&cache, body);
            }
        }
        // <Cube currency='USD' rate='1.0812'/>: 1 EUR = rate units, which is
        // what fend wants for EUR as the base (units per base).
        let text = std::fs::read_to_string(&cache).unwrap_or_default();
        let re = regex::Regex::new(r#"currency=['"]([A-Z]{3})['"]\s+rate=['"]([0-9.]+)['"]"#).unwrap();
        let mut m: std::collections::HashMap<String, f64> = re.captures_iter(&text)
            .filter_map(|c| Some((c[1].to_string(), c[2].parse::<f64>().ok()?))).collect();
        if !m.is_empty() { m.insert("EUR".into(), 1.0); }
        m
    })
}

fn context() -> fend_core::Context {
    let mut ctx = fend_core::Context::new();
    #[allow(deprecated)]
    ctx.set_exchange_rate_handler_v1(|cur: &str| -> Result<f64, Box<dyn std::error::Error + Send + Sync>> {
        rates().get(&cur.to_uppercase()).copied().ok_or_else(|| format!("no rate for {cur}").into())
    });
    ctx
}

/// The value of `expr`, or None when it isn't something to compute.
pub fn eval(expr: &str) -> Option<String> {
    let mut ctx = context();
    let r = fend_core::evaluate(expr, &mut ctx).ok()?;
    let out = r.get_main_result().trim().trim_start_matches("approx. ").to_string();
    if out.is_empty() { return None; }
    // At most four decimals (qalc's max_decimals 4).
    let re = regex::Regex::new(r"(\d+)\.(\d{5,})").unwrap();
    let out = re.replace_all(&out, |c: &regex::Captures| {
        let v: f64 = format!("{}.{}", &c[1], &c[2]).parse().unwrap_or(0.0);
        let s = format!("{v:.4}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }).into_owned();
    Some(out)
}
