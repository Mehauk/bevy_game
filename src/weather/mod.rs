use std::f32::consts::TAU;

use bevy::prelude::*;

use crate::utils::math::ease;
use crate::utils::registry::commands::{
    CommandAppExt, CommandArgs, CommandOutput, arg_f32, command,
};
use crate::utils::registry::debug_info::{DebugInfoAppExt, debug_info};

pub const MAX_WIND: f32 = 30.0;
pub const MAX_SURGE: f32 = 1.0;

const DEFAULT_CYCLE: f32 = 300.0;
const RELAX_SECS: f32 = 45.0;

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WeatherSystems {
    Forecast,
}

#[derive(Resource, Clone, Copy, Debug)]
pub struct Weather {
    pub enabled: bool,
    pub cycle_secs: f32,
    pub pinned: Option<f32>,
    pub severity: f32,
    pub wind_speed: f32,
    pub surge: f32,
    pub surge_rate: f32,
    pub gloom: f32,
}

pub fn forecast(elapsed: f32, cycle_secs: f32) -> f32 {
    if cycle_secs <= 0.0 {
        return 0.5;
    }
    let front = TAU * elapsed / cycle_secs;
    let fronts = 0.60 * (front - 1.9).sin()
        + 0.28 * (2.7 * front + 0.4).sin()
        + 0.12 * (5.3 * front + 3.0).sin();
    (0.5 + 0.5 * fronts).clamp(0.0, 1.0)
}

pub fn wind_at(severity: f32) -> f32 {
    MAX_WIND * severity.clamp(0.0, 1.0).powf(1.5)
}

pub fn surge_at(severity: f32) -> f32 {
    MAX_SURGE * severity.clamp(0.0, 1.0).powi(3)
}

pub fn gloom_at(severity: f32) -> f32 {
    ease(severity.clamp(0.0, 1.0))
}

impl Default for Weather {
    fn default() -> Self {
        let severity = forecast(0.0, DEFAULT_CYCLE);
        Self {
            enabled: true,
            cycle_secs: DEFAULT_CYCLE,
            pinned: None,
            severity,
            wind_speed: wind_at(severity),
            surge: surge_at(severity),
            surge_rate: 0.0,
            gloom: gloom_at(severity),
        }
    }
}

impl Weather {
    fn target(&self, elapsed: f32) -> f32 {
        match self.pinned {
            Some(pinned) => pinned,
            None if self.enabled => forecast(elapsed, self.cycle_secs),
            None => self.severity,
        }
    }

    fn advance(&mut self, elapsed: f32, dt: f32) {
        let target = self.target(elapsed);
        let before = surge_at(self.severity);
        let settled = self.severity;
        self.severity += (target - settled) * (1.0 - (-dt / RELAX_SECS).exp());
        self.wind_speed = wind_at(self.severity);
        self.gloom = gloom_at(self.severity);
        self.surge = surge_at(self.severity);
        self.surge_rate = if dt > 0.0 {
            (self.surge - before) / dt
        } else {
            0.0
        };
    }
}

pub struct WeatherPlugin;

impl Plugin for WeatherPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Weather>()
            .configure_sets(Update, WeatherSystems::Forecast)
            .add_systems(Update, advance_weather.in_set(WeatherSystems::Forecast));

        command!(
            app,
            "Pin the weather: <calm|moderate|storm|auto>",
            set_weather
        );
        command!(app, "Set the length of a weather cycle", set_weather_cycle);
        command!(app, "Toggle the weather cycle", toggle_weather_cycle);
        debug_info!(app, "Weather", debug_weather);
    }
}

fn advance_weather(time: Res<Time>, mut weather: ResMut<Weather>) {
    weather.advance(time.elapsed_secs(), time.delta_secs());
}

fn set_weather(
    args: Res<CommandArgs>,
    mut weather: ResMut<Weather>,
    mut output: ResMut<CommandOutput>,
) {
    let usage = "Usage: set_weather <calm|moderate|storm|auto>";
    let Some(name) = args.args.first().map(|name| name.as_str()) else {
        output.set(usage);
        return;
    };
    let severity = match name {
        "calm" => Some(0.0),
        "moderate" => Some(0.5),
        "storm" => Some(1.0),
        "auto" => None,
        _ => {
            output.set(usage);
            return;
        }
    };
    weather.pinned = severity;
    output.set(match severity {
        Some(value) => format!("Weather pinned to {name} ({:.0}%)", 100.0 * value),
        None => "Weather: the sky decides".to_string(),
    });
}

fn set_weather_cycle(
    args: Res<CommandArgs>,
    mut weather: ResMut<Weather>,
    mut output: ResMut<CommandOutput>,
) {
    let Some(secs) = arg_f32(
        &args,
        &mut output,
        0,
        "Usage: set_weather_cycle <seconds per cycle>",
    ) else {
        return;
    };
    if secs <= 0.0 {
        output.set("A weather cycle must last a positive time");
        return;
    }
    weather.cycle_secs = secs;
    output.set(format!("Weather cycle: {secs:.0}s"));
}

fn toggle_weather_cycle(mut weather: ResMut<Weather>, mut output: ResMut<CommandOutput>) {
    weather.enabled = !weather.enabled;
    output.set(format!(
        "Weather cycle: {}",
        if weather.enabled { "on" } else { "off" }
    ));
}

fn debug_weather(weather: Res<Weather>) -> Option<String> {
    let source = match weather.pinned {
        Some(_) => "pinned",
        None if weather.enabled => "auto",
        None => "frozen",
    };
    Some(format!(
        "{:.0}% rough, wind {:.1} m/s, surge {:+.2} m, {source}",
        100.0 * weather.severity,
        weather.wind_speed,
        weather.surge
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::time::TimeUpdateStrategy;

    const TICK: std::time::Duration = std::time::Duration::from_millis(250);

    fn sky(weather: Weather) -> Weather {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(TICK))
            .insert_resource(weather)
            .add_systems(Update, advance_weather);
        for _ in 0..1200 {
            app.update();
        }
        *app.world().resource::<Weather>()
    }

    #[test]
    fn the_world_starts_in_settled_weather() {
        let sky = Weather::default();
        assert!(
            sky.severity < 0.35,
            "a fresh world opens calm, got {}",
            sky.severity
        );
        assert_eq!(sky.pinned, None);
        assert!(sky.enabled);
    }

    #[test]
    fn the_forecast_stays_bounded_and_keeps_moving() {
        let mut lowest: f32 = 1.0;
        let mut highest: f32 = 0.0;
        for step in 0..2000 {
            let severity = forecast(step as f32 * 0.5, 300.0);
            assert!(
                (0.0..=1.0).contains(&severity),
                "the forecast never leaves the dial, got {severity}"
            );
            lowest = lowest.min(severity);
            highest = highest.max(severity);
        }
        assert!(
            highest - lowest > 0.5,
            "the sky actually changes, {lowest} against {highest}"
        );
    }

    #[test]
    fn the_forecast_turns_gently() {
        let mut worst: f32 = 0.0;
        for step in 0..2000 {
            let here = forecast(step as f32 * 0.1, 300.0);
            let ahead = forecast(step as f32 * 0.1 + 0.1, 300.0);
            worst = worst.max((ahead - here).abs());
        }
        assert!(
            worst < 0.01,
            "a front never snaps, it arrives, worst step {worst}"
        );
    }

    #[test]
    fn wind_and_surge_grow_with_the_storm() {
        assert_eq!(wind_at(0.0), 0.0);
        assert!((wind_at(1.0) - MAX_WIND).abs() < 1e-4);
        assert_eq!(surge_at(0.0), 0.0);
        assert!((surge_at(1.0) - MAX_SURGE).abs() < 1e-4);
        for step in 0..10 {
            let lower = surge_at(step as f32 * 0.1);
            let upper = surge_at(step as f32 * 0.1 + 0.1);
            assert!(upper >= lower, "a worse storm piles more water");
        }
    }

    #[test]
    fn gloom_darkens_as_the_storm_builds() {
        assert_eq!(gloom_at(0.0), 0.0);
        assert!((gloom_at(1.0) - 1.0).abs() < 1e-5);
        assert!(gloom_at(0.5) > gloom_at(0.4));
    }

    #[test]
    fn a_pinned_storm_arrives_over_time() {
        let settled = sky(Weather {
            pinned: Some(1.0),
            ..default()
        });
        assert!(
            (settled.severity - 1.0).abs() < 0.01,
            "a pinned storm eventually lands, got {}",
            settled.severity
        );
        assert!(
            settled.surge_rate.abs() < 1e-2,
            "and then it stops climbing"
        );
    }

    #[test]
    fn a_storm_piles_water_and_reports_the_flood_rate() {
        let mut weather = Weather::default();
        weather.pinned = Some(1.0);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(TICK))
            .insert_resource(weather)
            .add_systems(Update, advance_weather);
        let mut fastest: f32 = 0.0;
        for _ in 0..400 {
            app.update();
            fastest = fastest.max(app.world().resource::<Weather>().surge_rate);
        }
        let weather = app.world().resource::<Weather>();
        assert!(
            weather.surge > 0.5,
            "the surge came in, got {}",
            weather.surge
        );
        assert!(
            fastest > 0.0 && fastest < 0.05,
            "the surge floods at a sane pace, peaked at {fastest} m/s"
        );
    }

    #[test]
    fn a_frozen_sky_holds_the_weather_it_has() {
        let frozen = sky(Weather {
            enabled: false,
            severity: 0.2,
            ..default()
        });
        assert!(
            (frozen.severity - 0.2).abs() < 1e-3,
            "switching the cycle off stops the sky moving, got {}",
            frozen.severity
        );
    }

    #[test]
    fn the_cycle_length_resets_the_forecast() {
        let quick = forecast(60.0, 120.0);
        let slow = forecast(60.0, 600.0);
        assert!((quick - slow).abs() > 1e-3, "cycle length changes the sky");
        assert!(
            (forecast(0.0, 0.0) - 0.5).abs() < 1e-5,
            "no cycle means flat"
        );
    }
}
