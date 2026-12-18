use super::{
    settings,
    store::{ensure, Result, Store},
    Route, Selection, STALE,
};
use cm_domain::content::{ContentIndex, LayoutKind};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeMap, io::Read, net::Ipv4Addr, time::Duration};
const BAD:&str="Use an acstuff.ru or acmanager://race/online/join invitation with a public IPv4 address and httpPort.";
const SERVER: &str =
    "No valid Assetto Corsa /INFO response. Check the invitation and server availability.";
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Join {
    pub link: String,
    pub fingerprint: String,
    pub car: String,
    pub skin: String,
    pub driver: String,
    pub guid: String,
    pub password: String,
}
#[derive(Deserialize, Serialize)]
pub(super) struct Info {
    name: String,
    track: String,
    cars: Vec<String>,
    port: u16,
    #[serde(default)]
    tport: u16,
    cport: u16,
    pass: bool,
    pickup: bool,
    clients: u16,
    maxclients: u16,
}
fn address(link: &str) -> Result<(Ipv4Addr, u16)> {
    ensure(
        link.len() <= 4096 && !link.chars().any(char::is_control),
        BAD,
    )?;
    let (base, query) = link.trim().split_once('?').ok_or(BAD)?;
    ensure(
        matches!(
            base,
            "https://acstuff.ru/s/q:race/online/join"
                | "https://acstuff.club/s/q:race/online/join"
                | "acmanager://race/online/join"
        ),
        BAD,
    )?;
    let mut ip = None;
    let mut port = None;
    for (key, val) in url::form_urlencoded::parse(query.as_bytes()) {
        match key.as_ref() {
            "ip" if ip.is_none() => ip = Some(val.parse::<Ipv4Addr>().map_err(|_| BAD)?),
            "httpPort" if port.is_none() => port = Some(val.parse::<u16>().map_err(|_| BAD)?),
            "ip" | "httpPort" => return Err(BAD.into()),
            _ => {}
        }
    }
    let ip = ip.ok_or(BAD)?;
    let port = port.ok_or(BAD)?;
    let [a, b, c, _] = ip.octets();
    ensure(
        port > 0
            && a != 0
            && a < 224
            && !ip.is_private()
            && !ip.is_link_local()
            && !ip.is_loopback()
            && !ip.is_documentation()
            && !(a == 100 && (64..128).contains(&b))
            && !(a == 198 && (18..20).contains(&b))
            && !(a == 192 && b == 0 && c == 0),
        BAD,
    )?;
    Ok((ip, port))
}
pub(super) fn initial() -> Option<String> {
    let input = std::env::args_os().nth(1)?.into_string().ok()?;
    let (ip, http) = address(&input).ok()?;
    Some(format!(
        "acmanager://race/online/join?ip={ip}&httpPort={http}"
    ))
}
fn safe(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 180
        && s.trim() == s
        && !s.contains("..")
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_- .()".contains(&b))
}
fn track_id(value: &str) -> Result<(&str, u32)> {
    let mut build = 0;
    let id = if let Some(rest) = value.strip_prefix("csp/") {
        let (version, rest) = rest.split_once("/../").ok_or(SERVER)?;
        build = version.parse().map_err(|_| SERVER)?;
        ensure(build > 0, SERVER)?;
        let mut parts = rest.split("/../").peekable();
        while let Some(flag) = parts.next() {
            if parts.peek().is_some() {
                ensure(
                    flag.len() <= 16 && flag.bytes().all(|v| v.is_ascii_alphanumeric()),
                    SERVER,
                )?
            }
        }
        rest.rsplit("/../").next().ok_or(SERVER)?
    } else {
        value
    };
    ensure(safe(id), SERVER)?;
    Ok((id, build))
}
impl Info {
    fn fingerprint(&self, ip: Ipv4Addr) -> String {
        super::store::hash(
            &serde_json::to_vec(&(
                ip,
                self.port,
                self.tport,
                self.cport,
                &self.name,
                &self.track,
                &self.cars,
                self.pass,
                self.pickup,
            ))
            .unwrap_or_default(),
        )
    }
    fn fetch(link: &str) -> Result<(Self, Ipv4Addr)> {
        let (ip, port) = address(link)?;
        let client = reqwest::blocking::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .timeout(Duration::from_secs(6))
            .build()
            .map_err(|_| SERVER)?;
        let response = client
            .get(format!("http://{ip}:{port}/INFO"))
            .send()
            .map_err(|_| SERVER)?;
        ensure(response.status().is_success(), SERVER)?;
        let mut bytes = vec![];
        response
            .take(131073)
            .read_to_end(&mut bytes)
            .map_err(|_| SERVER)?;
        ensure(bytes.len() <= 131072, SERVER)?;
        let info: Self = serde_json::from_slice(&bytes).map_err(|_| SERVER)?;
        ensure(
            info.cport == port
                && info.port > 0
                && info.name.len() <= 512
                && !info.name.chars().any(char::is_control)
                && !info.cars.is_empty()
                && info.cars.len() <= 512
                && info.cars.iter().all(|v| safe(v)),
            SERVER,
        )?;
        track_id(&info.track)?;
        Ok((info, ip))
    }
}
fn layout(index: &ContentIndex, server: &str) -> Option<(String, String)> {
    let mut matches = index.tracks.iter().flat_map(|t| {
        t.layouts.iter().filter_map(move |l| {
            let id = &t.id.0;
            if !safe(id) || l.id.track != t.id {
                return None;
            }
            match &l.id.kind {
                LayoutKind::Default if server == id => Some((id.clone(), String::new())),
                LayoutKind::Named(n) if safe(n) && server == format!("{id}-{n}") => {
                    Some((id.clone(), n.clone()))
                }
                _ => None,
            }
        })
    });
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}
pub(super) fn describe(
    link: &str,
    index: &ContentIndex,
    route: &Route,
    guard: &Store,
) -> Result<Value> {
    let (info, ip) = Info::fetch(link)?;
    let (track, build) = track_id(&info.track)?;
    Ok(
        json!({"penaltyActive":super::mods::penalty_active(&route.game,guard),"ip":ip,"http":info.cport,"name":info.name,"cars":info.cars,"track":track,"installed":layout(index,track).is_some(),"build":build,"localBuild":super::mods::build(&route.game),"password":info.pass,"pickup":info.pickup,"clients":info.clients,"capacity":info.maxclients,"fingerprint":info.fingerprint(ip)}),
    )
}
fn remote(bytes: &[u8], info: &Info, ip: Ipv4Addr, join: &Join) -> Result<Vec<u8>> {
    let fields = [
        "REMOTE.ACTIVE",
        "REMOTE.PASSWORD",
        "CAR_0.MODEL",
        "CAR_0.SKIN",
        "CAR_0.DRIVER_NAME",
        "REPLAY.ACTIVE",
        "BENCHMARK.ACTIVE",
    ];
    let (original, mut data) = settings::edit(
        bytes,
        &fields,
        &BTreeMap::from([
            ("CAR_0.MODEL".into(), "-".into()),
            ("CAR_0.SKIN".into(), join.skin.clone()),
            ("CAR_0.DRIVER_NAME".into(), join.driver.clone()),
            ("REPLAY.ACTIVE".into(), "0".into()),
            ("BENCHMARK.ACTIVE".into(), "0".into()),
        ]),
    )?;
    ensure(
        original.get("REMOTE.ACTIVE").is_some_and(|v| v == "0")
            && original.get("REMOTE.PASSWORD").is_none_or(String::is_empty),
        "Start from an offline session without saved server credentials.",
    )?;
    let valid = |s: &str| {
        s.trim() == s
            && !s.chars().any(|c| {
                c.is_control() || matches!(c, ';' | '#' | '[' | ']' | '\u{2028}' | '\u{2029}')
            })
    };
    ensure(
        safe(&join.car)
            && safe(&join.skin)
            && valid(&join.driver)
            && !join.driver.is_empty()
            && join.driver.len() <= 64
            && join.guid.len() == 17
            && join.guid.starts_with("7656")
            && join.guid.bytes().all(|v| v.is_ascii_digit())
            && valid(&join.password)
            && join.password.len() <= 128
            && info.pass != join.password.is_empty(),
        "Check driver name, SteamID64 and server password. Avoid INI delimiters.",
    )?;
    let tcp = if info.tport == 0 {
        info.port
    } else {
        info.tport
    };
    let name: String = url::form_urlencoded::byte_serialize(info.name.as_bytes())
        .collect::<String>()
        .replace('+', "%20");
    let content = std::str::from_utf8(&data).map_err(|_| STALE)?;
    let nl = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut out = String::new();
    let mut skip = false;
    for line in content.split_inclusive('\n') {
        let trim = line.trim();
        if trim.starts_with('[') {
            skip = trim.eq_ignore_ascii_case("[REMOTE]");
            if skip {
                out.push_str(&format!("[REMOTE]\nACTIVE=1\nSERVER_IP={ip}\nSERVER_PORT={tcp}\nSERVER_HTTP_PORT={}\nSERVER_NAME={name}\nREQUESTED_CAR={}\nNAME={}\nTEAM=\nGUID={}\nPASSWORD={}\n",info.cport,join.car,join.driver,join.guid,join.password).replace('\n',nl));
                continue;
            }
        }
        if !skip {
            out.push_str(line)
        }
    }
    data.fill(0);
    ensure(out.contains("[REMOTE]"), STALE)?;
    Ok(out.into_bytes())
}
pub(super) fn prepare(
    join: Join,
    index: &ContentIndex,
    route: &Route,
    store: &Store,
) -> Result<super::Record> {
    let (info, ip) = Info::fetch(&join.link)?;
    ensure(
        join.fingerprint == info.fingerprint(ip) && info.pickup && info.cars.contains(&join.car),
        "The server changed or requires booking. Refresh the invitation.",
    )?;
    let (id, build) = track_id(&info.track)?;
    ensure(
        build == 0 || super::mods::build(&route.game) >= build,
        "Install and enable the required CSP build first.",
    )?;
    let (track, layout) = layout(index, id).ok_or(STALE)?;
    ensure(
        info.cars
            .iter()
            .all(|car| index.cars.iter().any(|c| &c.id.0 == car))
            && index.cars.iter().any(|c| {
                c.id.0 == join.car
                    && c.skins
                        .iter()
                        .any(|s| s.id.car == c.id && s.id.folder == join.skin)
            }),
        STALE,
    )?;
    let selection = Selection {
        car: join.car.clone(),
        skin: join.skin.clone(),
        track,
        layout,
        minutes: 10,
        weather: "3_clear".into(),
    };
    route.ready(&selection)?;
    let (stamp, prior) = store.snapshot()?;
    let data = remote(&prior, &info, ip, &join)?;
    store.apply_private(stamp, &data, format!("Online · {} · {id}", join.car))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stages_only_the_selected_server_and_refuses_injected_fields() {
        let source=b"[REMOTE]\r\nACTIVE=0\r\nPASSWORD=\r\n[CAR_0]\r\nSKIN=test\r\nDRIVER_NAME=local\r\nMODEL=-\r\n[REPLAY]\r\nACTIVE=0\r\n[BENCHMARK]\r\nACTIVE=0\r\n";
        let ip = Ipv4Addr::new(192, 0, 2, 4);
        let info = Info {
            name: "Example server".into(),
            port: 2000,
            tport: 29364,
            cport: 28364,
            track: "course".into(),
            cars: vec!["car".into()],
            pickup: true,
            clients: 1,
            maxclients: 10,
            pass: true,
        };
        let mut join = Join {
            link: String::new(),
            fingerprint: String::new(),
            car: "car".into(),
            skin: "blue".into(),
            driver: "Driver".into(),
            guid: "76560000000000000".into(),
            password: "example".into(),
        };
        let draft = String::from_utf8(remote(source, &info, ip, &join).unwrap()).unwrap();
        assert_eq!(draft.matches("[REMOTE]").count(), 1);
        assert!(draft.contains("SERVER_PORT=29364\r\nSERVER_HTTP_PORT=28364"));
        assert!(draft.contains("REQUESTED_CAR=car"));
        assert!(draft.contains("SKIN=blue"));
        assert!(remote(draft.as_bytes(), &info, ip, &join).is_err());
        join.driver = "a\nPASSWORD=b".into();
        assert!(remote(source, &info, ip, &join).is_err());
    }
    #[test]
    fn discord_invites() {
        for prefix in [
            "https://acstuff.ru/s/q:race/online/join",
            "acmanager://race/online/join",
        ] {
            assert_eq!(
                address(&format!("{prefix}?httpPort=28364&ip=217.182.198.238"))
                    .unwrap()
                    .1,
                28364
            );
            for ip in [
                "127.0.0.1",
                "localhost",
                "192.168.1.1",
                "169.254.169.254",
                "1.1.1.1&ip=8.8.8.8",
            ] {
                assert!(address(&format!("{prefix}?httpPort=28364&ip={ip}")).is_err())
            }
        }
        assert_eq!(
            track_id("csp/3465/../D/../ks_nordschleife-touristenfahrten").unwrap(),
            ("ks_nordschleife-touristenfahrten", 3465)
        );
        assert!(track_id("csp/3465/../../bad").is_err());
    }
}
