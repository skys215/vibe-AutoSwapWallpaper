use anyhow::{bail, Context, Result};
use chrono::{DateTime, FixedOffset, Local, NaiveDate, NaiveTime, Timelike, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use sunrise::{Coordinates, SolarDay, SolarEvent};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Location {
    pub automatic: bool,
    pub configured: bool,
    pub region: String,
    pub timezone: String,
    pub latitude: f64,
    pub longitude: f64,
}

impl Default for Location {
    fn default() -> Self {
        Self {
            automatic: true,
            configured: false,
            region: String::new(),
            timezone: String::new(),
            latitude: 0.0,
            longitude: 0.0,
        }
    }
}

impl Location {
    pub fn validate(&self) -> Result<Tz> {
        if !self.configured {
            bail!("请先在设置中获取或设置地区与时区");
        }
        if !self.latitude.is_finite()
            || !self.longitude.is_finite()
            || !(-90.0..=90.0).contains(&self.latitude)
            || !(-180.0..=180.0).contains(&self.longitude)
        {
            bail!("纬度必须在 -90～90，经度必须在 -180～180");
        }
        self.timezone
            .parse()
            .map_err(|_| anyhow::anyhow!("无效时区，请使用 Asia/Shanghai 等 IANA 时区名称"))
    }

    pub fn now(&self, utc: DateTime<Utc>) -> DateTime<FixedOffset> {
        match self.validate() {
            Ok(tz) => utc.with_timezone(&tz).fixed_offset(),
            Err(_) => utc.with_timezone(&Local).fixed_offset(),
        }
    }

    pub fn solar_time(&self, date: NaiveDate, event: SolarEvent) -> Result<NaiveTime> {
        let tz = self.validate()?;
        let coordinates = Coordinates::new(self.latitude, self.longitude).context("无效经纬度")?;
        // 事件按 UTC 日期计算，跨日期变更线时需要匹配所选时区的当地日期。
        for delta in [-1, 0, 1] {
            let Some(day) = date.checked_add_signed(chrono::Duration::days(delta)) else {
                continue;
            };
            if let Some(time) = SolarDay::new(coordinates, day).event_time(event) {
                let local = time.with_timezone(&tz);
                if local.date_naive() == date {
                    return Ok(local
                        .time()
                        .with_second(0)
                        .unwrap()
                        .with_nanosecond(0)
                        .unwrap());
                }
            }
        }
        bail!("该地区当天无此日出/日落事件（可能处于极昼或极夜），已跳过")
    }
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(12))
        .build()
}

pub fn detect() -> Result<Location> {
    #[derive(Deserialize)]
    struct Response {
        success: bool,
        message: Option<String>,
        city: Option<String>,
        region: Option<String>,
        country: Option<String>,
        latitude: Option<f64>,
        longitude: Option<f64>,
        timezone: Option<Zone>,
    }
    #[derive(Deserialize)]
    struct Zone {
        id: String,
    }
    let response: Response = agent()
        .get("https://ipwho.is/")
        .call()
        .context("自动定位请求失败，请检查网络或手动设置地区")?
        .into_json()
        .context("自动定位返回格式无效")?;
    if !response.success {
        bail!("自动定位失败：{}", response.message.unwrap_or_default());
    }
    let location = Location {
        automatic: true,
        configured: true,
        region: [response.country, response.region, response.city]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" / "),
        latitude: response.latitude.context("定位结果缺少纬度")?,
        longitude: response.longitude.context("定位结果缺少经度")?,
        timezone: response.timezone.context("定位结果缺少时区")?.id,
    };
    location.validate()?;
    Ok(location)
}

pub fn search(city: &str) -> Result<Vec<Location>> {
    #[derive(Deserialize)]
    struct Response {
        #[serde(default)]
        results: Vec<Place>,
    }
    #[derive(Deserialize)]
    struct Place {
        name: String,
        #[serde(default)]
        country: String,
        #[serde(default)]
        admin1: String,
        latitude: f64,
        longitude: f64,
        timezone: Option<String>,
    }
    if city.trim().chars().count() < 2 {
        bail!("请输入至少两个字符的城市名称");
    }
    let response: Response = agent()
        .get("https://geocoding-api.open-meteo.com/v1/search")
        .query("name", city.trim())
        .query("count", "8")
        .query("language", "zh")
        .call()
        .context("城市搜索失败，请检查网络或直接输入经纬度")?
        .into_json()
        .context("城市搜索返回格式无效")?;
    let results: Vec<_> = response
        .results
        .into_iter()
        .filter_map(|p| {
            Some(Location {
                automatic: false,
                configured: true,
                region: format!("{} / {} / {}", p.country, p.admin1, p.name),
                latitude: p.latitude,
                longitude: p.longitude,
                timezone: p.timezone?,
            })
        })
        .filter(|p| p.validate().is_ok())
        .collect();
    if results.is_empty() {
        bail!("未找到城市，请尝试英文名称或手动输入经纬度和时区");
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn shanghai() -> Location {
        Location {
            automatic: false,
            configured: true,
            region: "上海".into(),
            timezone: "Asia/Shanghai".into(),
            latitude: 31.23,
            longitude: 121.47,
        }
    }

    #[test]
    fn solar_times_and_polar_night() {
        let date = NaiveDate::from_ymd_opt(2026, 6, 21).unwrap();
        let location = shanghai();
        let rise = location.solar_time(date, SolarEvent::Sunrise).unwrap();
        let set = location.solar_time(date, SolarEvent::Sunset).unwrap();
        assert!((4..=5).contains(&rise.hour()), "{rise}");
        assert!((18..=19).contains(&set.hour()), "{set}");
        let polar = Location {
            latitude: 89.0,
            longitude: 0.0,
            timezone: "UTC".into(),
            ..location
        };
        assert!(polar.solar_time(date, SolarEvent::Sunset).is_err());
    }

    #[test]
    fn timezone_handles_dst_and_invalid_coordinates() {
        let mut location = shanghai();
        location.timezone = "America/New_York".into();
        assert_eq!(
            location
                .now(Utc.with_ymd_and_hms(2026, 1, 1, 12, 0, 0).unwrap())
                .hour(),
            7
        );
        assert_eq!(
            location
                .now(Utc.with_ymd_and_hms(2026, 7, 1, 12, 0, 0).unwrap())
                .hour(),
            8
        );
        location.latitude = f64::NAN;
        assert!(location.validate().is_err());
        location.latitude = 91.0;
        assert!(location.validate().is_err());
        location.latitude = 31.23;
        location.timezone = "invalid/timezone".into();
        assert!(location.validate().is_err());
    }

    #[test]
    fn solar_events_follow_local_date_at_date_line() {
        let location = Location {
            timezone: "Pacific/Kiritimati".into(),
            latitude: 1.87,
            longitude: -157.43,
            ..shanghai()
        };
        let date = NaiveDate::from_ymd_opt(2026, 6, 21).unwrap();
        assert!((5..=7).contains(
            &location
                .solar_time(date, SolarEvent::Sunrise)
                .unwrap()
                .hour()
        ));
        assert!((17..=19).contains(
            &location
                .solar_time(date, SolarEvent::Sunset)
                .unwrap()
                .hour()
        ));
    }

    #[test]
    #[ignore = "需要访问 IP 定位及城市搜索服务"]
    fn live_location_services() -> Result<()> {
        let location = detect()?;
        location.validate()?;
        assert!(!location.region.is_empty());
        let results = search("Shanghai")?;
        assert!(results
            .iter()
            .any(|place| place.timezone == "Asia/Shanghai"));
        Ok(())
    }
}
