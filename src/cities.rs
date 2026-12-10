//! Global city / timezone alias table for the world clock.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

/// A city with its IANA timezone and searchable lowercase aliases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CityEntry {
    /// Canonical display name, e.g. "Tokyo".
    pub name: &'static str,
    /// IANA timezone name, e.g. "Asia/Tokyo".
    pub tz: &'static str,
    /// Lowercase aliases (airport codes, nicknames, alternate spellings).
    pub aliases: &'static [&'static str],
}

/// All known cities.
pub const CITIES: &[CityEntry] = &[
    CityEntry {
        name: "New York",
        tz: "America/New_York",
        aliases: &["nyc", "new york city", "manhattan", "jfk"],
    },
    CityEntry {
        name: "Los Angeles",
        tz: "America/Los_Angeles",
        aliases: &["la", "lax"],
    },
    CityEntry {
        name: "San Francisco",
        tz: "America/Los_Angeles",
        aliases: &["sf", "sfo"],
    },
    CityEntry {
        name: "Chicago",
        tz: "America/Chicago",
        aliases: &["chi", "ord", "windy city"],
    },
    CityEntry {
        name: "Toronto",
        tz: "America/Toronto",
        aliases: &["yyz", "t dot"],
    },
    CityEntry {
        name: "Mexico City",
        tz: "America/Mexico_City",
        aliases: &["cdmx", "mex"],
    },
    CityEntry {
        name: "Sao Paulo",
        tz: "America/Sao_Paulo",
        aliases: &["sampa", "gru"],
    },
    CityEntry {
        name: "Buenos Aires",
        tz: "America/Argentina/Buenos_Aires",
        aliases: &["baires"],
    },
    CityEntry {
        name: "Lima",
        tz: "America/Lima",
        aliases: &["lim"],
    },
    CityEntry {
        name: "Bogota",
        tz: "America/Bogota",
        aliases: &["bog"],
    },
    CityEntry {
        name: "Santiago",
        tz: "America/Santiago",
        aliases: &["scl"],
    },
    CityEntry {
        name: "London",
        tz: "Europe/London",
        aliases: &["lhr", "uk", "uk capital"],
    },
    CityEntry {
        name: "Paris",
        tz: "Europe/Paris",
        aliases: &["cdg"],
    },
    CityEntry {
        name: "Berlin",
        tz: "Europe/Berlin",
        aliases: &["ber"],
    },
    CityEntry {
        name: "Madrid",
        tz: "Europe/Madrid",
        aliases: &["mad"],
    },
    CityEntry {
        name: "Rome",
        tz: "Europe/Rome",
        aliases: &["fco", "roma"],
    },
    CityEntry {
        name: "Amsterdam",
        tz: "Europe/Amsterdam",
        aliases: &["ams"],
    },
    CityEntry {
        name: "Zurich",
        tz: "Europe/Zurich",
        aliases: &["zrh"],
    },
    CityEntry {
        name: "Stockholm",
        tz: "Europe/Stockholm",
        aliases: &["arn"],
    },
    CityEntry {
        name: "Oslo",
        tz: "Europe/Oslo",
        aliases: &["osl"],
    },
    CityEntry {
        name: "Copenhagen",
        tz: "Europe/Copenhagen",
        aliases: &["cph"],
    },
    CityEntry {
        name: "Helsinki",
        tz: "Europe/Helsinki",
        aliases: &["hel"],
    },
    CityEntry {
        name: "Reykjavik",
        tz: "Atlantic/Reykjavik",
        aliases: &["kef"],
    },
    CityEntry {
        name: "Dublin",
        tz: "Europe/Dublin",
        aliases: &["dub"],
    },
    CityEntry {
        name: "Lisbon",
        tz: "Europe/Lisbon",
        aliases: &["lis", "lisboa"],
    },
    CityEntry {
        name: "Vienna",
        tz: "Europe/Vienna",
        aliases: &["vie", "wien"],
    },
    CityEntry {
        name: "Prague",
        tz: "Europe/Prague",
        aliases: &["prg", "praha"],
    },
    CityEntry {
        name: "Warsaw",
        tz: "Europe/Warsaw",
        aliases: &["waw", "warszawa"],
    },
    CityEntry {
        name: "Budapest",
        tz: "Europe/Budapest",
        aliases: &["bud"],
    },
    CityEntry {
        name: "Athens",
        tz: "Europe/Athens",
        aliases: &["ath"],
    },
    CityEntry {
        name: "Istanbul",
        tz: "Europe/Istanbul",
        aliases: &["ist", "constantinople"],
    },
    CityEntry {
        name: "Moscow",
        tz: "Europe/Moscow",
        aliases: &["svo", "moskva"],
    },
    CityEntry {
        name: "Kyiv",
        tz: "Europe/Kyiv",
        aliases: &["kbp", "kiev"],
    },
    CityEntry {
        name: "Cairo",
        tz: "Africa/Cairo",
        aliases: &["cai"],
    },
    CityEntry {
        name: "Lagos",
        tz: "Africa/Lagos",
        aliases: &["los"],
    },
    CityEntry {
        name: "Nairobi",
        tz: "Africa/Nairobi",
        aliases: &["nbo"],
    },
    CityEntry {
        name: "Johannesburg",
        tz: "Africa/Johannesburg",
        aliases: &["jnb", "joburg"],
    },
    CityEntry {
        name: "Cape Town",
        tz: "Africa/Johannesburg",
        aliases: &["cpt", "capetown"],
    },
    CityEntry {
        name: "Casablanca",
        tz: "Africa/Casablanca",
        aliases: &["cmn"],
    },
    CityEntry {
        name: "Tel Aviv",
        tz: "Asia/Jerusalem",
        aliases: &["tlv"],
    },
    CityEntry {
        name: "Riyadh",
        tz: "Asia/Riyadh",
        aliases: &["ruh"],
    },
    CityEntry {
        name: "Dubai",
        tz: "Asia/Dubai",
        aliases: &["dxb", "uae"],
    },
    CityEntry {
        name: "Abu Dhabi",
        tz: "Asia/Dubai",
        aliases: &["auh"],
    },
    CityEntry {
        name: "Doha",
        tz: "Asia/Qatar",
        aliases: &["doh"],
    },
    CityEntry {
        name: "Tehran",
        tz: "Asia/Tehran",
        aliases: &["thr"],
    },
    CityEntry {
        name: "Karachi",
        tz: "Asia/Karachi",
        aliases: &["khi"],
    },
    CityEntry {
        name: "Mumbai",
        tz: "Asia/Kolkata",
        aliases: &["bom", "bombay"],
    },
    CityEntry {
        name: "Delhi",
        tz: "Asia/Kolkata",
        aliases: &["del", "new delhi"],
    },
    CityEntry {
        name: "Bangalore",
        tz: "Asia/Kolkata",
        aliases: &["blr", "bengaluru"],
    },
    CityEntry {
        name: "Kolkata",
        tz: "Asia/Kolkata",
        aliases: &["ccu", "calcutta"],
    },
    CityEntry {
        name: "Dhaka",
        tz: "Asia/Dhaka",
        aliases: &["dac"],
    },
    CityEntry {
        name: "Colombo",
        tz: "Asia/Colombo",
        aliases: &["cmb"],
    },
    CityEntry {
        name: "Kathmandu",
        tz: "Asia/Kathmandu",
        aliases: &["ktm"],
    },
    CityEntry {
        name: "Yangon",
        tz: "Asia/Yangon",
        aliases: &["rgn", "rangoon"],
    },
    CityEntry {
        name: "Bangkok",
        tz: "Asia/Bangkok",
        aliases: &["bkk"],
    },
    CityEntry {
        name: "Hanoi",
        tz: "Asia/Ho_Chi_Minh",
        aliases: &["han"],
    },
    CityEntry {
        name: "Ho Chi Minh City",
        tz: "Asia/Ho_Chi_Minh",
        aliases: &["sgn", "saigon"],
    },
    CityEntry {
        name: "Singapore",
        tz: "Asia/Singapore",
        aliases: &["sin", "sg"],
    },
    CityEntry {
        name: "Kuala Lumpur",
        tz: "Asia/Kuala_Lumpur",
        aliases: &["kul", "kl"],
    },
    CityEntry {
        name: "Jakarta",
        tz: "Asia/Jakarta",
        aliases: &["cgk"],
    },
    CityEntry {
        name: "Manila",
        tz: "Asia/Manila",
        aliases: &["mnl"],
    },
    CityEntry {
        name: "Hong Kong",
        tz: "Asia/Hong_Kong",
        aliases: &["hkg", "hk"],
    },
    CityEntry {
        name: "Taipei",
        tz: "Asia/Taipei",
        aliases: &["tpe"],
    },
    CityEntry {
        name: "Shanghai",
        tz: "Asia/Shanghai",
        aliases: &["sha"],
    },
    CityEntry {
        name: "Beijing",
        tz: "Asia/Shanghai",
        aliases: &["pek", "peking"],
    },
    CityEntry {
        name: "Shenzhen",
        tz: "Asia/Shanghai",
        aliases: &["szx"],
    },
    CityEntry {
        name: "Seoul",
        tz: "Asia/Seoul",
        aliases: &["sel", "icn"],
    },
    CityEntry {
        name: "Tokyo",
        tz: "Asia/Tokyo",
        aliases: &["tyo", "edo"],
    },
    CityEntry {
        name: "Osaka",
        tz: "Asia/Tokyo",
        aliases: &["kix"],
    },
    CityEntry {
        name: "Sapporo",
        tz: "Asia/Tokyo",
        aliases: &["cts"],
    },
    CityEntry {
        name: "Perth",
        tz: "Australia/Perth",
        aliases: &["per"],
    },
    CityEntry {
        name: "Adelaide",
        tz: "Australia/Adelaide",
        aliases: &["adl"],
    },
    CityEntry {
        name: "Darwin",
        tz: "Australia/Darwin",
        aliases: &["drw"],
    },
    CityEntry {
        name: "Brisbane",
        tz: "Australia/Brisbane",
        aliases: &["bne"],
    },
    CityEntry {
        name: "Sydney",
        tz: "Australia/Sydney",
        aliases: &["syd"],
    },
    CityEntry {
        name: "Melbourne",
        tz: "Australia/Melbourne",
        aliases: &["mel"],
    },
    CityEntry {
        name: "Auckland",
        tz: "Pacific/Auckland",
        aliases: &["akl"],
    },
    CityEntry {
        name: "Wellington",
        tz: "Pacific/Auckland",
        aliases: &["wlg"],
    },
    CityEntry {
        name: "Honolulu",
        tz: "Pacific/Honolulu",
        aliases: &["hnl"],
    },
    CityEntry {
        name: "Anchorage",
        tz: "America/Anchorage",
        aliases: &["anc"],
    },
    CityEntry {
        name: "Vancouver",
        tz: "America/Vancouver",
        aliases: &["yvr"],
    },
    CityEntry {
        name: "Seattle",
        tz: "America/Los_Angeles",
        aliases: &["sea"],
    },
    CityEntry {
        name: "Portland",
        tz: "America/Los_Angeles",
        aliases: &["pdx"],
    },
    CityEntry {
        name: "Denver",
        tz: "America/Denver",
        aliases: &["den"],
    },
    CityEntry {
        name: "Phoenix",
        tz: "America/Phoenix",
        aliases: &["phx"],
    },
    CityEntry {
        name: "Salt Lake City",
        tz: "America/Denver",
        aliases: &["slc"],
    },
    CityEntry {
        name: "Dallas",
        tz: "America/Chicago",
        aliases: &["dfw"],
    },
    CityEntry {
        name: "Houston",
        tz: "America/Chicago",
        aliases: &["hou"],
    },
    CityEntry {
        name: "Austin",
        tz: "America/Chicago",
        aliases: &["aus"],
    },
    CityEntry {
        name: "San Diego",
        tz: "America/Los_Angeles",
        aliases: &["sd"],
    },
    CityEntry {
        name: "Las Vegas",
        tz: "America/Los_Angeles",
        aliases: &["vegas", "las"],
    },
    CityEntry {
        name: "Miami",
        tz: "America/New_York",
        aliases: &["mia"],
    },
    CityEntry {
        name: "Atlanta",
        tz: "America/New_York",
        aliases: &["atl"],
    },
    CityEntry {
        name: "Boston",
        tz: "America/New_York",
        aliases: &["bos"],
    },
    CityEntry {
        name: "Washington DC",
        tz: "America/New_York",
        aliases: &["dc", "washington"],
    },
    CityEntry {
        name: "Philadelphia",
        tz: "America/New_York",
        aliases: &["phl", "philly"],
    },
    CityEntry {
        name: "Detroit",
        tz: "America/Detroit",
        aliases: &["dtw"],
    },
    CityEntry {
        name: "Minneapolis",
        tz: "America/Chicago",
        aliases: &["msp"],
    },
    CityEntry {
        name: "St. Louis",
        tz: "America/Chicago",
        aliases: &["stl", "st louis"],
    },
    CityEntry {
        name: "New Orleans",
        tz: "America/Chicago",
        aliases: &["nola", "msy"],
    },
    CityEntry {
        name: "Montreal",
        tz: "America/Toronto",
        aliases: &["yul", "mtl"],
    },
    CityEntry {
        name: "Calgary",
        tz: "America/Edmonton",
        aliases: &["yyc"],
    },
    CityEntry {
        name: "Edmonton",
        tz: "America/Edmonton",
        aliases: &["yeg"],
    },
    CityEntry {
        name: "Winnipeg",
        tz: "America/Winnipeg",
        aliases: &["ywg"],
    },
    CityEntry {
        name: "Halifax",
        tz: "America/Halifax",
        aliases: &["yhz"],
    },
    CityEntry {
        name: "Panama City",
        tz: "America/Panama",
        aliases: &["pty"],
    },
    CityEntry {
        name: "San Juan",
        tz: "America/Puerto_Rico",
        aliases: &["sju"],
    },
    CityEntry {
        name: "Havana",
        tz: "America/Havana",
        aliases: &["hav"],
    },
    CityEntry {
        name: "Kingston",
        tz: "America/Jamaica",
        aliases: &["kin"],
    },
    CityEntry {
        name: "Caracas",
        tz: "America/Caracas",
        aliases: &["ccs"],
    },
    CityEntry {
        name: "Quito",
        tz: "America/Guayaquil",
        aliases: &["uio"],
    },
    CityEntry {
        name: "La Paz",
        tz: "America/La_Paz",
        aliases: &["lpb"],
    },
    CityEntry {
        name: "Asuncion",
        tz: "America/Asuncion",
        aliases: &["asu"],
    },
    CityEntry {
        name: "Montevideo",
        tz: "America/Montevideo",
        aliases: &["mvd"],
    },
    CityEntry {
        name: "Brasilia",
        tz: "America/Sao_Paulo",
        aliases: &["bsb"],
    },
    CityEntry {
        name: "Rio de Janeiro",
        tz: "America/Sao_Paulo",
        aliases: &["rio", "gig"],
    },
    CityEntry {
        name: "Recife",
        tz: "America/Recife",
        aliases: &["rec"],
    },
    CityEntry {
        name: "Salvador",
        tz: "America/Bahia",
        aliases: &["ssa"],
    },
    CityEntry {
        name: "Fortaleza",
        tz: "America/Fortaleza",
        aliases: &["for"],
    },
    CityEntry {
        name: "Manaus",
        tz: "America/Manaus",
        aliases: &["mao"],
    },
    CityEntry {
        name: "Nuuk",
        tz: "America/Nuuk",
        aliases: &["goh", "godthab"],
    },
    CityEntry {
        name: "Tbilisi",
        tz: "Asia/Tbilisi",
        aliases: &["tbs"],
    },
    CityEntry {
        name: "Yerevan",
        tz: "Asia/Yerevan",
        aliases: &["evn"],
    },
    CityEntry {
        name: "Baku",
        tz: "Asia/Baku",
        aliases: &["gyd"],
    },
    CityEntry {
        name: "Tashkent",
        tz: "Asia/Tashkent",
        aliases: &["tas"],
    },
    CityEntry {
        name: "Almaty",
        tz: "Asia/Almaty",
        aliases: &["ala"],
    },
    CityEntry {
        name: "Astana",
        tz: "Asia/Almaty",
        aliases: &["nqz"],
    },
    CityEntry {
        name: "Ulaanbaatar",
        tz: "Asia/Ulaanbaatar",
        aliases: &["uln"],
    },
    CityEntry {
        name: "Vladivostok",
        tz: "Asia/Vladivostok",
        aliases: &["vvo"],
    },
    CityEntry {
        name: "Novosibirsk",
        tz: "Asia/Novosibirsk",
        aliases: &["ovb"],
    },
    CityEntry {
        name: "Omsk",
        tz: "Asia/Omsk",
        aliases: &["oms"],
    },
    CityEntry {
        name: "Yekaterinburg",
        tz: "Asia/Yekaterinburg",
        aliases: &["svx"],
    },
    CityEntry {
        name: "Kabul",
        tz: "Asia/Kabul",
        aliases: &["kbl"],
    },
    CityEntry {
        name: "Islamabad",
        tz: "Asia/Karachi",
        aliases: &["isb"],
    },
    CityEntry {
        name: "Lahore",
        tz: "Asia/Karachi",
        aliases: &["lhe"],
    },
    CityEntry {
        name: "Chittagong",
        tz: "Asia/Dhaka",
        aliases: &["cgb"],
    },
    CityEntry {
        name: "Phnom Penh",
        tz: "Asia/Phnom_Penh",
        aliases: &["pnh"],
    },
    CityEntry {
        name: "Vientiane",
        tz: "Asia/Vientiane",
        aliases: &["vte"],
    },
    CityEntry {
        name: "Macau",
        tz: "Asia/Macau",
        aliases: &["mfm"],
    },
    CityEntry {
        name: "Port Moresby",
        tz: "Pacific/Port_Moresby",
        aliases: &["pom"],
    },
    CityEntry {
        name: "Suva",
        tz: "Pacific/Fiji",
        aliases: &["suv"],
    },
    CityEntry {
        name: "Papeete",
        tz: "Pacific/Tahiti",
        aliases: &["ppt"],
    },
    CityEntry {
        name: "Guam",
        tz: "Pacific/Guam",
        aliases: &["gum"],
    },
    CityEntry {
        name: "Chagos",
        tz: "Indian/Chagos",
        aliases: &["diego garcia"],
    },
    CityEntry {
        name: "Kiritimati",
        tz: "Pacific/Kiritimati",
        aliases: &["christmas island"],
    },
    CityEntry {
        name: "Chatham Islands",
        tz: "Pacific/Chatham",
        aliases: &["chatham"],
    },
];

/// Trim, lowercase and collapse internal whitespace.
pub fn normalize(query: &str) -> String {
    let mut normalized = String::with_capacity(query.len());
    for word in query.split_whitespace() {
        if !normalized.is_empty() {
            normalized.push(' ');
        }
        for c in word.chars() {
            normalized.extend(c.to_lowercase());
        }
    }
    normalized
}

/// Resolve a free-form city query against canonical names and aliases.
pub fn lookup_city(query: &str) -> Option<&'static CityEntry> {
    let normalized = normalize(query);
    if normalized.is_empty() {
        return None;
    }
    CITIES.iter().find(|entry| {
        entry.name.eq_ignore_ascii_case(normalized.as_str())
            || entry
                .aliases
                .iter()
                .any(|alias| *alias == normalized.as_str())
    })
}

/// Sorted canonical names for pickers.
pub fn city_names() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = CITIES.iter().map(|entry| entry.name).collect();
    names.sort_unstable();
    names.dedup();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    use chrono_tz::Tz;
    use std::collections::HashSet;
    use std::str::FromStr;

    #[test]
    fn every_timezone_is_valid_and_non_empty() {
        for city in CITIES {
            assert!(!city.tz.is_empty(), "{} has an empty timezone", city.name);
            assert!(
                Tz::from_str(city.tz).is_ok(),
                "{} has invalid timezone {}",
                city.name,
                city.tz
            );
        }
    }

    #[test]
    fn table_has_enough_cities() {
        assert!(CITIES.len() >= 110, "only {} cities", CITIES.len());
    }

    #[test]
    fn aliases_are_unique() {
        let mut seen = HashSet::new();
        for city in CITIES {
            for alias in city.aliases {
                assert!(
                    seen.insert(*alias),
                    "duplicate alias {alias} in {}",
                    city.name
                );
            }
        }
    }

    #[test]
    fn lookup_resolves_common_queries() {
        assert_eq!(lookup_city("tokyo").map(|city| city.name), Some("Tokyo"));
        assert_eq!(lookup_city("nyc").map(|city| city.name), Some("New York"));
        assert_eq!(
            lookup_city("  San   Francisco ").map(|city| city.name),
            Some("San Francisco")
        );
        assert_eq!(
            lookup_city("sao paulo").map(|city| city.name),
            Some("Sao Paulo")
        );
        assert_eq!(lookup_city("mumbai").map(|city| city.name), Some("Mumbai"));
    }

    #[test]
    fn lookup_unknown_city_is_none() {
        assert!(lookup_city("atlantis").is_none());
    }

    #[test]
    fn aliases_are_lowercase_and_non_empty() {
        for city in CITIES {
            for alias in city.aliases {
                assert!(!alias.is_empty(), "{} has an empty alias", city.name);
                assert_eq!(
                    *alias,
                    alias.to_lowercase().as_str(),
                    "{} has non-lowercase alias {alias}",
                    city.name
                );
            }
        }
    }

    #[test]
    fn city_names_are_sorted_and_unique() {
        let names = city_names();
        let mut expected = names.clone();
        expected.sort_unstable();
        expected.dedup();
        assert_eq!(names, expected);
        assert_eq!(names.len(), CITIES.len());
    }
}
