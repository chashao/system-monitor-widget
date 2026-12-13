//! Pure active-adapter selection: which interface's counters and gateway the
//! widget follows. VPN tunnels, loopback and Hyper-V / WSL switches are always
//! excluded, so with a VPN up the widget keeps following the physical adapter.

use std::net::Ipv4Addr;

/// IANA ifType values used by Windows' MIB_IF_ROW2::Type.
pub mod if_type {
    pub const ETHERNET_CSMACD: u32 = 6;
    pub const PPP: u32 = 23;
    pub const SOFTWARE_LOOPBACK: u32 = 24;
    pub const PROP_VIRTUAL: u32 = 53;
    pub const IEEE80211: u32 = 71;
    pub const TUNNEL: u32 = 131;
    pub const WWANPP: u32 = 243;
    pub const WWANPP2: u32 = 244;
}

/// Everything the selector needs to know about an interface that has a
/// default (0.0.0.0/0) route.
#[derive(Debug, Clone, PartialEq)]
pub struct AdapterCandidate {
    pub index: u32,
    /// Friendly name, e.g. "Wi-Fi", "Ethernet 2".
    pub alias: String,
    /// Driver description, e.g. "Intel(R) Wi-Fi 6E AX211 160MHz".
    pub description: String,
    pub if_type: u32,
    /// MIB_IF_ROW2 HardwareInterface flag (true for real NICs).
    pub hardware: bool,
    pub oper_up: bool,
    pub gateway: Option<Ipv4Addr>,
    /// Route metric + interface metric (lower wins, like Windows routing).
    pub metric: u32,
}

/// Substrings (lower-case) of descriptions/aliases of virtual adapters and VPN clients.
/// Note: "Microsoft Hyper-V Network Adapter" (a VM's own NIC) is deliberately
/// *not* matched; only the host-side "Hyper-V Virtual Ethernet Adapter" is.
const VIRTUAL_MARKERS: &[&str] = &[
    "hyper-v virtual",
    "vethernet",
    "wsl",
    "virtual",
    "vpn",
    "tap-windows",
    "tap adapter",
    "wireguard",
    "wintun",
    "tunnel",
    "anyconnect",
    "globalprotect",
    "pangp",
    "fortinet",
    "forticlient",
    "zscaler",
    "tailscale",
    "zerotier",
    "openvpn",
    "nordlynx",
    "loopback",
    "vmware",
    "virtualbox",
    "npcap",
    "teredo",
    "isatap",
    "docker",
];

/// True for interfaces that must never be the "active adapter".
pub fn is_excluded(c: &AdapterCandidate) -> bool {
    use if_type::*;
    if matches!(c.if_type, SOFTWARE_LOOPBACK | TUNNEL | PPP | PROP_VIRTUAL) {
        return true;
    }
    if !c.hardware {
        return true;
    }
    let desc = c.description.to_lowercase();
    let alias = c.alias.to_lowercase();
    VIRTUAL_MARKERS
        .iter()
        .any(|m| desc.contains(m) || alias.contains(m))
}

/// Lowest-metric, up, non-excluded interface that has a default gateway.
pub fn select_active(candidates: &[AdapterCandidate]) -> Option<&AdapterCandidate> {
    candidates
        .iter()
        .filter(|c| c.oper_up && c.gateway.is_some() && !is_excluded(c))
        .min_by_key(|c| (c.metric, c.index))
}

/// Name-only heuristic used where we only have interface names (non-Windows
/// builds, which read counters from sysinfo).
pub fn is_virtual_name(name: &str) -> bool {
    let n = name.to_lowercase();
    n == "lo"
        || n.starts_with("lo:")
        || n.starts_with("docker")
        || n.starts_with("br-")
        || n.starts_with("veth")
        || n.starts_with("virbr")
        || n.starts_with("tun")
        || n.starts_with("tap")
        || n.starts_with("wg")
        || VIRTUAL_MARKERS.iter().any(|m| n.contains(m))
}

/// Parse Linux `/proc/net/route` and return (interface, gateway) for the
/// lowest-metric default route. Used by the non-Windows stub collectors.
pub fn parse_proc_net_route(text: &str) -> Option<(String, Ipv4Addr)> {
    text.lines()
        .skip(1)
        .filter_map(|line| {
            let f: Vec<&str> = line.split_whitespace().collect();
            if f.len() < 7 || f[1] != "00000000" {
                return None;
            }
            let gw = u32::from_str_radix(f[2], 16).ok()?;
            if gw == 0 {
                return None;
            }
            let metric: u32 = f[6].parse().ok()?;
            // The file stores the address in host (little-endian) byte order.
            Some((metric, f[0].to_string(), Ipv4Addr::from(gw.swap_bytes())))
        })
        .min_by_key(|(m, _, _)| *m)
        .map(|(_, iface, gw)| (iface, gw))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(index: u32, alias: &str, desc: &str, if_type: u32, metric: u32) -> AdapterCandidate {
        AdapterCandidate {
            index,
            alias: alias.into(),
            description: desc.into(),
            if_type,
            hardware: true,
            oper_up: true,
            gateway: Some(Ipv4Addr::new(192, 168, 1, 1)),
            metric,
        }
    }

    #[test]
    fn excludes_tunnels_loopback_and_virtual_switches() {
        use if_type::*;
        assert!(is_excluded(&cand(
            1,
            "Loopback",
            "Software Loopback Interface 1",
            SOFTWARE_LOOPBACK,
            0
        )));
        assert!(is_excluded(&cand(
            2,
            "vEthernet (WSL)",
            "Hyper-V Virtual Ethernet Adapter",
            ETHERNET_CSMACD,
            5
        )));
        assert!(is_excluded(&cand(
            3,
            "Corp VPN",
            "WireGuard Tunnel",
            PROP_VIRTUAL,
            1
        )));
        assert!(is_excluded(&cand(
            4,
            "Ethernet 3",
            "Cisco AnyConnect Secure Mobility Client Virtual Miniport Adapter",
            ETHERNET_CSMACD,
            1
        )));
        assert!(!is_excluded(&cand(
            5,
            "Wi-Fi",
            "Intel(R) Wi-Fi 6E AX211 160MHz",
            IEEE80211,
            35
        )));
        // Inside a VM, the guest's own NIC is the physical adapter.
        assert!(!is_excluded(&cand(
            7,
            "Ethernet",
            "Microsoft Hyper-V Network Adapter",
            ETHERNET_CSMACD,
            10
        )));
        let mut soft = cand(6, "Ethernet 4", "Some NIC", ETHERNET_CSMACD, 1);
        soft.hardware = false;
        assert!(is_excluded(&soft));
    }

    #[test]
    fn vpn_with_lower_metric_does_not_win() {
        use if_type::*;
        let c = vec![
            cand(10, "Wi-Fi", "Intel(R) Wi-Fi 6E AX211", IEEE80211, 50),
            cand(11, "Corp VPN", "Wintun Userspace Tunnel", PROP_VIRTUAL, 1),
            cand(
                12,
                "Ethernet",
                "Realtek PCIe GbE Family Controller",
                ETHERNET_CSMACD,
                25,
            ),
        ];
        assert_eq!(select_active(&c).unwrap().alias, "Ethernet");
    }

    #[test]
    fn needs_gateway_and_up() {
        use if_type::*;
        let mut a = cand(1, "Ethernet", "Realtek", ETHERNET_CSMACD, 1);
        a.oper_up = false;
        let mut b = cand(2, "Wi-Fi", "Intel", IEEE80211, 2);
        b.gateway = None;
        assert_eq!(select_active(&[a, b]), None);
    }

    #[test]
    fn name_heuristic() {
        assert!(is_virtual_name("lo"));
        assert!(is_virtual_name("docker0"));
        assert!(is_virtual_name("wg0"));
        assert!(is_virtual_name("vEthernet (WSL)"));
        assert!(!is_virtual_name("eth0"));
        assert!(!is_virtual_name("wlp2s0"));
    }

    #[test]
    fn parses_default_route() {
        let text =
            "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n\
eth0\t00000000\t0101A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0\n\
wlan0\t00000000\t0100000A\t0003\t0\t0\t600\t00000000\t0\t0\t0\n\
eth0\t0001A8C0\t00000000\t0001\t0\t0\t100\t00FFFFFF\t0\t0\t0\n";
        assert_eq!(
            parse_proc_net_route(text),
            Some(("eth0".to_string(), Ipv4Addr::new(192, 168, 1, 1)))
        );
        assert_eq!(parse_proc_net_route("header only\n"), None);
    }
}
