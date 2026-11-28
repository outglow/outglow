pub const NAMES: [&str; 16] = ["NEIGHBORS", "HEARD", "ROUTES", "DISCOVERIES", "BTT", "HELD", "BCAST", "APS_DUPS", "GROUPS", "BINDINGS", "ADDR_MAP", "CHILDREN", "INDIRECT", "CANDIDATES", "APS_ACKED", "MAX_TRANSFER"];

pub const MAX: usize = 255;

pub fn var(name: &str) -> String {
    format!("ZIGBEE_{name}")
}

pub fn parse(name: &str, value: &str) -> Result<usize, String> {
    let n: usize = value.trim().parse().map_err(|_| format!("{}={value:?}: not a number of entries", var(name)))?;
    match n <= MAX {
        true => Ok(n),
        false => Err(format!("{}={n}: more than the {MAX} entries a ZDO management response counts in its octet", var(name))),
    }
}

pub fn generated(env: impl Fn(&str) -> Option<String>) -> Result<String, String> {
    NAMES
        .iter()
        .map(|name| match env(&var(name)).map(|v| parse(name, &v)).transpose()? {
            Some(n) => Ok(format!("pub const {name}: Option<usize> = Some({n});\n")),
            None => Ok(format!("pub const {name}: Option<usize> = None;\n")),
        })
        .collect()
}
