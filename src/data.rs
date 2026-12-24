//! Smart meter data, for meters that follow the Dutch DSMR standard
//! (and the subset of IEC 62056-21 that DSMR is built on).

pub const MAX_TARIFFS: usize = 2; // IEC 62056-21 allows 256, DSMR specifies 2
pub const MAX_PHASES: usize = 3;
pub const MAX_DEVS: usize = 4; // DSMR allows up to 4 M-bus devices
pub const MAX_EVENTS: usize = 10; // DSMR logs at most 10 power failure events

/// One power failure from the power failure event log.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PowerFailureEvent {
    /// End of the failure, Unix time.
    pub end_time: i64,
    /// Duration in seconds.
    pub duration: u32,
}

/// An M-bus device attached to the meter (gas, water, heat, slave meter).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MbusDevice {
    pub device_type: u8,
    pub id: String,
    pub valve: i8,
    pub counter: f64,
    /// Time of the last counter reading, Unix time.
    pub counter_timestamp: i64,
    pub counter_unit: String,
}

/// Everything we read from a telegram. Energy is in kWh, power in kW,
/// voltage in V and current in A, as the meter reports them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MeterData {
    pub header: String,
    pub equipment_id: String,
    /// Telegram time, Unix time.
    pub timestamp: i64,

    pub p1_version_major: u8,
    pub p1_version_minor: u8,
    pub tariff: u8,
    pub switch_position: i8,

    /// Index 0 is the total (if the meter sends it), 1 and 2 are the tariffs.
    pub e_in: [f64; MAX_TARIFFS + 1],
    pub e_out: [f64; MAX_TARIFFS + 1],
    pub p_in_total: f64,
    pub p_out_total: f64,
    pub p_threshold: f64,
    pub current: [f64; MAX_PHASES],
    pub voltage: [f64; MAX_PHASES],
    pub p_in: [f64; MAX_PHASES],
    pub p_out: [f64; MAX_PHASES],

    pub power_failures: u32,
    pub power_failures_long: u32,
    pub voltage_sags: [u32; MAX_PHASES],
    pub voltage_swells: [u32; MAX_PHASES],
    /// Number of events the meter says are in its log.
    pub power_failure_event_count: u32,
    pub power_failure_events: Vec<PowerFailureEvent>,

    pub text_message: String,
    pub text_message_codes: String,

    pub devices: [MbusDevice; MAX_DEVS],

    // Objects only some meters send: `None` when the meter never sent them.
    /// Belgium: version of the Fluvius P1 specification (0-0:96.1.4).
    pub version_info: Option<String>,
    /// Belgium: average demand in the current quarter hour, kW (1-0:1.4.0).
    pub average_demand: Option<f64>,
    /// Belgium: highest quarter-hour average demand this month, (Unix time, kW) (1-0:1.6.0).
    pub max_demand_month: Option<(i64, f64)>,
    /// Current limit per phase, A (1-0:31.4.0, 51.4.0, 71.4.0).
    pub fuse_threshold: [Option<f64>; MAX_PHASES],
    /// Reactive power, kvar (1-0:3.7.0, 4.7.0).
    pub reactive_in_total: Option<f64>,
    pub reactive_out_total: Option<f64>,
    /// Reactive power per phase, kvar (1-0:23.7.0, 24.7.0, ...).
    pub reactive_in: [Option<f64>; MAX_PHASES],
    pub reactive_out: [Option<f64>; MAX_PHASES],
    /// Reactive energy, kvarh (1-0:3.8.0, 4.8.0).
    pub reactive_energy_in: Option<f64>,
    pub reactive_energy_out: Option<f64>,
}

impl MeterData {
    /// Energy delivered to the client per tariff (index 0 = tariff 1), kWh.
    /// Meters with a single register (1-0:1.8.0, e.g. in Sweden and
    /// Luxembourg) report it as tariff 1, like dsmr-reader does.
    pub fn delivered(&self) -> [f64; 2] {
        tariffs_or_total(&self.e_in)
    }

    /// Energy returned by the client per tariff, kWh. See [`Self::delivered`].
    pub fn returned(&self) -> [f64; 2] {
        tariffs_or_total(&self.e_out)
    }
}

fn tariffs_or_total(registers: &[f64; MAX_TARIFFS + 1]) -> [f64; 2] {
    if registers[1] == 0.0 && registers[2] == 0.0 { [registers[0], 0.0] } else { [registers[1], registers[2]] }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tariff_registers_win() {
        let d = MeterData { e_in: [9.0, 1.0, 2.0], e_out: [9.0, 0.0, 3.0], ..Default::default() };
        assert_eq!(d.delivered(), [1.0, 2.0]);
        assert_eq!(d.returned(), [0.0, 3.0]);
    }

    #[test]
    fn total_register_as_tariff_1() {
        let d = MeterData { e_in: [5.5, 0.0, 0.0], ..Default::default() };
        assert_eq!(d.delivered(), [5.5, 0.0]);
        assert_eq!(MeterData::default().returned(), [0.0, 0.0]);
    }
}
