//! What counts as evidence: pure judgements over logs and captures.

/// The supplicant only says that EAP failed; the RADIUS log has to name the certificate.
pub(crate) fn certificate_rejected(supplicant_log: &str, radius_log: &str) -> bool {
    supplicant_log.contains("CTRL-EVENT-EAP-FAILURE")
        && radius_log.contains("Alert write:fatal:unknown CA")
}
/// A crashed authenticator also reports no authorized station, so it must still be answering.
pub(crate) fn stayed_denied(authenticator_alive: bool, authorized: bool) -> bool {
    authenticator_alive && !authorized
}
/// Packets the capture must contain before a wired run counts as evidence.
pub(crate) fn missing_packets(decoded: &str) -> Vec<&'static str> {
    [
        "EAPOL",
        "Access-Accept",
        "Access-Reject",
        "ICMP echo request",
        "ICMP echo reply",
    ]
    .into_iter()
    .filter(|packet| !decoded.contains(packet))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAILURE: &str = "rskc0: CTRL-EVENT-EAP-FAILURE EAP authentication failed";
    const UNKNOWN_CA: &str = "(11) eap_tls: ERROR: (TLS) TLS - Alert write:fatal:unknown CA";

    #[test]
    fn certificate_rejection_needs_the_server_to_say_so() {
        assert!(certificate_rejected(FAILURE, UNKNOWN_CA));
        assert!(!certificate_rejected(
            FAILURE,
            "Info: Ready to process requests"
        ));
        assert!(!certificate_rejected("", UNKNOWN_CA));
    }

    #[test]
    fn an_incomplete_capture_is_not_evidence() {
        let full = "EAPOL start\nRADIUS, Access-Accept (2)\nRADIUS, Access-Reject (3)\nICMP echo request\nICMP echo reply";
        assert!(missing_packets(full).is_empty());
        assert_eq!(missing_packets("").len(), 5);
        assert_eq!(
            missing_packets(&full.replace("Access-Reject", "")),
            ["Access-Reject"]
        );
    }
    #[test]
    fn a_dead_authenticator_proves_nothing() {
        assert!(stayed_denied(true, false));
        assert!(!stayed_denied(false, false));
        assert!(!stayed_denied(true, true));
    }
    #[test]
    fn another_tls_alert_is_not_an_unknown_ca() {
        let other = "(11) eap_tls: ERROR: (TLS) TLS - Alert write:fatal:bad certificate";
        assert!(!certificate_rejected(FAILURE, other));
    }
}
