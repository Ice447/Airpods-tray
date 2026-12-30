// SPDX-License-Identifier: GPL-3.0-or-later
//! Pure, IO-free implementation of the Apple Accessory Control Protocol (AACP)
//! subset needed for AirPods Pro 2 battery reporting, ear detection, and noise control.
//!
//! Protocol byte layouts are based on LibrePods' reverse-engineering work (GPL-3.0).

/// Bluetooth Classic L2CAP PSM used by Apple AirPods for AACP.
pub const AACP_PSM: u16 = 0x1001;

/// Common 4-byte header prefix for AACP data frames.
pub const HEADER_BYTES: [u8; 4] = [0x04, 0x00, 0x04, 0x00];

/// Initial handshake packet sent after opening the L2CAP channel.
pub const HANDSHAKE_PACKET: [u8; 16] = [
    0x00, 0x00, 0x04, 0x00, 0x01, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];

/// Enables AirPods Pro 2 feature reporting (including Adaptive Audio).
pub const FEATURE_FLAGS_PACKET: [u8; 14] = [
    0x04,
    0x00,
    0x04,
    0x00,
    opcodes::SET_FEATURE_FLAGS,
    0x00,
    0xFF,
    0x00,
    0x00,
    0x00,
    0x00,
    0x00,
    0x00,
    0x00,
];

/// Subscribes to asynchronous telemetry notifications (battery, ear detection, etc.).
pub const REQUEST_NOTIFICATIONS_PACKET: [u8; 10] = [
    0x04,
    0x00,
    0x04,
    0x00,
    opcodes::REQUEST_NOTIFICATIONS,
    0x00,
    0xFF,
    0xFF,
    0xFF,
    0xFF,
];

/// AACP opcodes referenced by this applet.
pub mod opcodes {
    pub const BATTERY_INFO: u8 = 0x04;
    pub const EAR_DETECTION: u8 = 0x06;
    pub const CONTROL_COMMAND: u8 = 0x09;
    pub const REQUEST_NOTIFICATIONS: u8 = 0x0F;
    pub const SET_FEATURE_FLAGS: u8 = 0x4D;
}

/// Control command identifiers (opcode `0x09`).
pub mod control_ids {
    pub const LISTENING_MODE: u8 = 0x0D;
    pub const ALLOW_OFF_OPTION: u8 = 0x34;
}

/// Hardware component reported inside a battery telemetry frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BatteryComponent {
    Headphone,
    Left,
    Right,
    Case,
}

impl BatteryComponent {
    fn from_byte(value: u8) -> Option<Self> {
        match value {
            0x01 => Some(Self::Headphone),
            0x02 => Some(Self::Right),
            0x04 => Some(Self::Left),
            0x08 => Some(Self::Case),
            _ => None,
        }
    }
}

/// Charging state for an individual AirPods battery component.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChargingState {
    #[default]
    Unknown,
    Charging,
    Discharging,
    Disconnected,
}

impl ChargingState {
    fn from_byte(value: u8) -> Self {
        match value {
            0x01 => Self::Charging,
            0x02 => Self::Discharging,
            0x04 => Self::Disconnected,
            _ => Self::Unknown,
        }
    }

    pub fn is_charging(self) -> bool {
        self == Self::Charging
    }

    pub fn is_connected(self) -> bool {
        !matches!(self, Self::Disconnected)
    }
}

/// Battery level and charging state for one component.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ComponentBattery {
    pub level: u8,
    pub state: ChargingState,
}

impl ComponentBattery {
    /// Returns the level clamped to `0..=100` if the component is connected.
    pub fn available_level(self) -> Option<u8> {
        if self.state.is_connected() && self.level <= 100 {
            Some(self.level)
        } else {
            None
        }
    }
}

/// Aggregated battery status across Left, Right, Case (and single-unit fallback).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BatteryInfo {
    pub left: Option<ComponentBattery>,
    pub right: Option<ComponentBattery>,
    pub case: Option<ComponentBattery>,
    pub headphone: Option<ComponentBattery>,
}

impl BatteryInfo {
    /// Merges newly received component readings into the existing snapshot.
    ///
    /// AirPods may omit the case when both buds are out and the lid is closed,
    /// so previously known case data is preserved unless explicitly updated as
    /// disconnected.
    pub fn merge(&mut self, update: BatteryInfo) {
        if update.left.is_some() {
            self.left = update.left;
        }
        if update.right.is_some() {
            self.right = update.right;
        }
        if let Some(case) = update.case
            && (case.state.is_connected() || self.case.is_none())
        {
            self.case = Some(case);
        }
        if update.headphone.is_some() {
            self.headphone = update.headphone;
        }
    }

    /// Returns the headline percentage to display in the panel.
    ///
    /// Uses the lowest available percentage of the Left and Right earbuds so
    /// the user sees when either bud is running low.
    pub fn panel_percentage(&self) -> Option<u8> {
        let left = self.left.and_then(ComponentBattery::available_level);
        let right = self.right.and_then(ComponentBattery::available_level);
        match (left, right) {
            (Some(l), Some(r)) => Some(l.min(r)),
            (Some(l), None) => Some(l),
            (None, Some(r)) => Some(r),
            (None, None) => self.headphone.and_then(ComponentBattery::available_level),
        }
    }
}

/// Physical placement reported by an AirPod's optical/skin-detect sensors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EarPlacement {
    InEar,
    OutOfEar,
    InCase,
    #[default]
    Disconnected,
}

impl EarPlacement {
    fn from_byte(value: u8) -> Option<Self> {
        match value {
            0x00 => Some(Self::InEar),
            0x01 => Some(Self::OutOfEar),
            0x02 => Some(Self::InCase),
            0x03 => Some(Self::Disconnected),
            _ => None,
        }
    }

    pub fn is_in_ear(self) -> bool {
        self == Self::InEar
    }
}

/// Ear detection snapshot for the primary and secondary AirPods.
///
/// AirPods dynamically swap primary/secondary roles, so auto-pause logic should
/// inspect [`Self::in_ear_count`] rather than assuming a fixed L/R ordering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EarDetection {
    pub primary: EarPlacement,
    pub secondary: EarPlacement,
}

impl EarDetection {
    pub fn in_ear_count(self) -> u8 {
        u8::from(self.primary.is_in_ear()) + u8::from(self.secondary.is_in_ear())
    }
}

/// AirPods Pro 2 listening / noise control modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoiseControlMode {
    Off = 1,
    NoiseCancellation = 2,
    Transparency = 3,
    Adaptive = 4,
}

impl NoiseControlMode {
    pub fn from_byte(value: u8) -> Option<Self> {
        match value {
            1 => Some(Self::Off),
            2 => Some(Self::NoiseCancellation),
            3 => Some(Self::Transparency),
            4 => Some(Self::Adaptive),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::NoiseCancellation => "ANC",
            Self::Transparency => "Transp.",
            Self::Adaptive => "Adaptive",
        }
    }

    pub const ALL: [Self; 4] = [
        Self::Off,
        Self::Transparency,
        Self::Adaptive,
        Self::NoiseCancellation,
    ];
}

/// Typed events decoded from incoming AACP packets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AacpEvent {
    Battery(BatteryInfo),
    EarDetection(EarDetection),
    NoiseControl(NoiseControlMode),
    AllowOffOption(bool),
}

/// Builds an AACP control command frame (`opcode 0x09`).
pub fn build_control_command(identifier: u8, value: &[u8]) -> Vec<u8> {
    let mut packet = Vec::with_capacity(11);
    packet.extend_from_slice(&HEADER_BYTES);
    packet.push(opcodes::CONTROL_COMMAND);
    packet.push(0x00);
    packet.push(identifier);
    for i in 0..4 {
        packet.push(value.get(i).copied().unwrap_or(0));
    }
    packet
}

/// Builds a command to switch the AirPods Pro 2 noise control / listening mode.
pub fn build_noise_control_command(mode: NoiseControlMode) -> Vec<u8> {
    build_control_command(control_ids::LISTENING_MODE, &[mode as u8])
}

/// Enables or disables the `Off` listening mode option (`0x34`).
///
/// AirPods Pro 2 firmware ignores `ListeningMode::Off` unless this setting is
/// enabled (`0x01`) first.
pub fn build_allow_off_command(allow: bool) -> Vec<u8> {
    build_control_command(
        control_ids::ALLOW_OFF_OPTION,
        &[if allow { 0x01 } else { 0x02 }],
    )
}

/// Parses a single raw AACP L2CAP packet into a typed event.
///
/// Returns `None` for non-AACP headers, unknown opcodes, or malformed/truncated
/// frames. Never panics on arbitrary input.
pub fn parse_packet(packet: &[u8]) -> Option<AacpEvent> {
    if packet.len() < 6 || !packet.starts_with(&HEADER_BYTES) {
        return None;
    }

    let opcode = packet[4];
    let payload = &packet[4..];

    match opcode {
        opcodes::BATTERY_INFO => parse_battery(payload).map(AacpEvent::Battery),
        opcodes::EAR_DETECTION => parse_ear_detection(packet).map(AacpEvent::EarDetection),
        opcodes::CONTROL_COMMAND => parse_control_command(payload),
        _ => None,
    }
}

fn parse_battery(payload: &[u8]) -> Option<BatteryInfo> {
    // payload layout: [0x04, 0x00, count, (component, 0x01, level, status, 0x01) * count]
    if payload.len() < 3 {
        return None;
    }
    let count = usize::from(payload[2]);
    let expected_len = 3usize.checked_add(count.checked_mul(5)?)?;
    if payload.len() < expected_len {
        return None;
    }

    let mut info = BatteryInfo::default();
    let mut saw_component = false;

    for i in 0..count {
        let base = 3 + i * 5;
        let component = BatteryComponent::from_byte(payload[base]);
        let level = payload[base + 2];
        let state = ChargingState::from_byte(payload[base + 3]);

        let Some(component) = component else {
            continue;
        };
        saw_component = true;
        let reading = ComponentBattery { level, state };

        match component {
            BatteryComponent::Left => info.left = Some(reading),
            BatteryComponent::Right => info.right = Some(reading),
            BatteryComponent::Case => info.case = Some(reading),
            BatteryComponent::Headphone => info.headphone = Some(reading),
        }
    }

    saw_component.then_some(info)
}

fn parse_ear_detection(packet: &[u8]) -> Option<EarDetection> {
    // packet layout: [0x04, 0x00, 0x04, 0x00, 0x06, 0x00, primary, secondary]
    if packet.len() < 8 {
        return None;
    }
    let primary = EarPlacement::from_byte(packet[6])?;
    let secondary = EarPlacement::from_byte(packet[7])?;
    Some(EarDetection { primary, secondary })
}

fn parse_control_command(payload: &[u8]) -> Option<AacpEvent> {
    // payload layout: [0x09, 0x00, identifier, val0, val1, val2, val3]
    if payload.len() < 7 {
        return None;
    }
    let identifier = payload[2];
    let first_value = payload[3];

    match identifier {
        control_ids::LISTENING_MODE => {
            NoiseControlMode::from_byte(first_value).map(AacpEvent::NoiseControl)
        }
        control_ids::ALLOW_OFF_OPTION => Some(AacpEvent::AllowOffOption(first_value == 0x01)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_full_battery_packet() {
        let packet = [
            0x04, 0x00, 0x04, 0x00, // header
            0x04, 0x00, // battery opcode
            0x03, // count = 3
            0x04, 0x01, 82, 0x02, 0x01, // Left: 82%, discharging
            0x02, 0x01, 76, 0x02, 0x01, // Right: 76%, discharging
            0x08, 0x01, 64, 0x01, 0x01, // Case: 64%, charging
        ];

        let event = parse_packet(&packet);
        assert_eq!(
            event,
            Some(AacpEvent::Battery(BatteryInfo {
                left: Some(ComponentBattery {
                    level: 82,
                    state: ChargingState::Discharging,
                }),
                right: Some(ComponentBattery {
                    level: 76,
                    state: ChargingState::Discharging,
                }),
                case: Some(ComponentBattery {
                    level: 64,
                    state: ChargingState::Charging,
                }),
                headphone: None,
            }))
        );

        if let Some(AacpEvent::Battery(info)) = event {
            assert_eq!(info.panel_percentage(), Some(76));
        }
    }

    #[test]
    fn panel_percentage_skips_disconnected_bud() {
        let info = BatteryInfo {
            left: Some(ComponentBattery {
                level: 90,
                state: ChargingState::Discharging,
            }),
            right: Some(ComponentBattery {
                level: 0,
                state: ChargingState::Disconnected,
            }),
            case: None,
            headphone: None,
        };
        assert_eq!(info.panel_percentage(), Some(90));
    }

    #[test]
    fn battery_merge_preserves_last_known_case_when_disconnected() {
        let mut current = BatteryInfo {
            left: Some(ComponentBattery {
                level: 80,
                state: ChargingState::Discharging,
            }),
            right: Some(ComponentBattery {
                level: 80,
                state: ChargingState::Discharging,
            }),
            case: Some(ComponentBattery {
                level: 55,
                state: ChargingState::Discharging,
            }),
            headphone: None,
        };

        current.merge(BatteryInfo {
            left: Some(ComponentBattery {
                level: 78,
                state: ChargingState::Discharging,
            }),
            right: None,
            case: Some(ComponentBattery {
                level: 0,
                state: ChargingState::Disconnected,
            }),
            headphone: None,
        });

        assert_eq!(current.left.map(|b| b.level), Some(78));
        assert_eq!(current.right.map(|b| b.level), Some(80));
        assert_eq!(current.case.map(|b| b.level), Some(55));
    }

    #[test]
    fn parses_ear_detection_states() {
        let packet = [0x04, 0x00, 0x04, 0x00, 0x06, 0x00, 0x00, 0x01];
        assert_eq!(
            parse_packet(&packet),
            Some(AacpEvent::EarDetection(EarDetection {
                primary: EarPlacement::InEar,
                secondary: EarPlacement::OutOfEar,
            }))
        );

        let in_case = [0x04, 0x00, 0x04, 0x00, 0x06, 0x00, 0x02, 0x03];
        assert_eq!(
            parse_packet(&in_case),
            Some(AacpEvent::EarDetection(EarDetection {
                primary: EarPlacement::InCase,
                secondary: EarPlacement::Disconnected,
            }))
        );
    }

    #[test]
    fn parses_and_builds_noise_control_commands() {
        let cmd = build_noise_control_command(NoiseControlMode::NoiseCancellation);
        assert_eq!(
            cmd,
            vec![
                0x04, 0x00, 0x04, 0x00, 0x09, 0x00, 0x0D, 0x02, 0x00, 0x00, 0x00
            ]
        );
        assert_eq!(
            parse_packet(&cmd),
            Some(AacpEvent::NoiseControl(NoiseControlMode::NoiseCancellation))
        );
    }

    #[test]
    fn parses_and_builds_allow_off_command() {
        let enable = build_allow_off_command(true);
        assert_eq!(
            enable,
            vec![
                0x04, 0x00, 0x04, 0x00, 0x09, 0x00, 0x34, 0x01, 0x00, 0x00, 0x00
            ]
        );
        assert_eq!(parse_packet(&enable), Some(AacpEvent::AllowOffOption(true)));

        let disable = build_allow_off_command(false);
        assert_eq!(
            parse_packet(&disable),
            Some(AacpEvent::AllowOffOption(false))
        );
    }

    #[test]
    fn rejects_malformed_or_truncated_packets() {
        assert_eq!(parse_packet(&[]), None);
        assert_eq!(parse_packet(&[0x00, 0x00, 0x04, 0x00, 0x04, 0x00]), None);
        // Truncated battery frame declaring 3 components
        assert_eq!(
            parse_packet(&[0x04, 0x00, 0x04, 0x00, 0x04, 0x00, 0x03, 0x04, 0x01]),
            None
        );
        // Truncated ear detection frame
        assert_eq!(
            parse_packet(&[0x04, 0x00, 0x04, 0x00, 0x06, 0x00, 0x00]),
            None
        );
        // Unknown ear status byte
        assert_eq!(
            parse_packet(&[0x04, 0x00, 0x04, 0x00, 0x06, 0x00, 0x99, 0x00]),
            None
        );
    }

    #[test]
    fn static_packets_have_expected_headers() {
        assert_eq!(&HANDSHAKE_PACKET[..4], &[0x00, 0x00, 0x04, 0x00]);
        assert_eq!(
            &FEATURE_FLAGS_PACKET[..6],
            &[0x04, 0x00, 0x04, 0x00, 0x4D, 0x00]
        );
        assert_eq!(
            &REQUEST_NOTIFICATIONS_PACKET[..6],
            &[0x04, 0x00, 0x04, 0x00, 0x0F, 0x00]
        );
    }
}
