use anyhow::{Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Schedule {
    pub time: String,
    pub image: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DisplaySchedule {
    pub display_id: String,
    pub schedules: Vec<Schedule>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct OriginalWallpaper {
    pub display_id: String,
    pub wallpaper: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub schema_version: u32,
    pub enabled: bool,
    pub autostart: bool,
    pub restore_on_exit: RestoreOnExit,
    pub target_display_ids: Vec<String>,
    pub display_schedules: Vec<DisplaySchedule>,
    pub original_wallpapers: Vec<OriginalWallpaper>,
    pub location: crate::location::Location,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RestoreOnExit {
    Ask,
    Restore,
    Keep,
}

impl Default for RestoreOnExit {
    fn default() -> Self {
        Self::Ask
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            schema_version: 1,
            enabled: false,
            autostart: false,
            restore_on_exit: RestoreOnExit::Ask,
            target_display_ids: Vec::new(),
            display_schedules: Vec::new(),
            original_wallpapers: Vec::new(),
            location: crate::location::Location::default(),
        }
    }
}

impl Config {
    pub fn path() -> Result<PathBuf> {
        let dirs = ProjectDirs::from("", "AutoSwapWallpaper", "AutoSwapWallpaper")
            .context("无法找到应用配置目录")?;
        Ok(dirs.config_dir().join("config.json"))
    }

    pub fn load() -> Result<Self> {
        let path = Self::path()?;
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = fs::read_to_string(&path)
            .with_context(|| format!("读取配置失败: {}", path.display()))?;
        Ok(serde_json::from_str(&text).context("解析配置失败")?)
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::path()?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self)?;
        fs::write(&path, text).with_context(|| format!("保存配置失败: {}", path.display()))
    }

    pub fn active_schedule_mut(&mut self) -> Option<&mut DisplaySchedule> {
        let id = self.target_display_ids.first()?.clone();
        self.display_schedules
            .iter_mut()
            .find(|x| x.display_id == id)
    }

    pub fn active_schedule(&self) -> Option<&DisplaySchedule> {
        let id = self.target_display_ids.first()?;
        self.display_schedules.iter().find(|x| &x.display_id == id)
    }

    pub fn save_original_if_missing(&mut self, display_id: &str) -> Result<()> {
        if self
            .original_wallpapers
            .iter()
            .any(|x| x.display_id == display_id)
        {
            return Ok(());
        }
        self.original_wallpapers.push(OriginalWallpaper {
            display_id: display_id.into(),
            wallpaper: crate::wallpaper::current(display_id)?,
        });
        Ok(())
    }
}

pub fn validate_schedule(schedule: &Schedule) -> Option<String> {
    if schedule.time != "sunrise" && schedule.time != "sunset" {
        let Some((hour, minute)) = schedule
            .time
            .split_once(':')
            .map(|(h, m)| (h.parse::<u32>(), m.parse::<u32>()))
        else {
            return Some("时间格式必须是 HH:MM".into());
        };
        if hour.ok().filter(|h| *h < 24).is_none() || minute.ok().filter(|m| *m < 60).is_none() {
            return Some("时间格式必须是有效的 HH:MM".into());
        }
    }
    if schedule.image.trim().is_empty() || !std::path::Path::new(&schedule.image).is_file() {
        return Some("图片文件不存在或不可读，已跳过".into());
    }
    None
}

impl Schedule {
    pub fn resolved_time(
        &self,
        location: &crate::location::Location,
        date: chrono::NaiveDate,
    ) -> Result<chrono::NaiveTime> {
        match self.time.as_str() {
            "sunrise" => location.solar_time(date, sunrise::SolarEvent::Sunrise),
            "sunset" => location.solar_time(date, sunrise::SolarEvent::Sunset),
            time => chrono::NaiveTime::parse_from_str(time, "%H:%M").context("无效的固定时间"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_configs_keep_fixed_times_and_default_location() {
        let config: Config = serde_json::from_str(r#"{"display_schedules":[{"display_id":"test","schedules":[{"time":"08:30","image":"a.jpg"}]}]}"#).unwrap();
        assert!(!config.location.configured);
        let schedule = &config.display_schedules[0].schedules[0];
        let date = chrono::NaiveDate::from_ymd_opt(2026, 6, 21).unwrap();
        assert_eq!(
            schedule
                .resolved_time(&config.location, date)
                .unwrap()
                .to_string(),
            "08:30:00"
        );
        let solar = Schedule {
            time: "sunrise".into(),
            image: String::new(),
        };
        assert!(solar.resolved_time(&config.location, date).is_err());
        let invalid = Schedule {
            time: "25:61".into(),
            image: String::new(),
        };
        assert!(invalid.resolved_time(&config.location, date).is_err());
        let reloaded: Config =
            serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap();
        assert_eq!(reloaded.display_schedules, config.display_schedules);
    }
}
