#[cfg(test)]
use super::profile::ProviderProfile;
use super::profile::{ProfileLimits, MIB};

pub const MIN_PART_SIZE: u64 = 8 * MIB;
pub const PROXY_PART_SIZE: u64 = 8 * MIB;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartPlan {
    ZeroByte,
    Multipart { part_size: u64, part_count: u64 },
}

impl PartPlan {
    #[cfg(test)]
    pub const fn part_size(self) -> Option<u64> {
        match self {
            Self::ZeroByte => None,
            Self::Multipart { part_size, .. } => Some(part_size),
        }
    }

    pub const fn part_count(self) -> u64 {
        match self {
            Self::ZeroByte => 0,
            Self::Multipart { part_count, .. } => part_count,
        }
    }

    #[cfg(test)]
    pub const fn covered_bytes(self) -> u64 {
        match self {
            Self::ZeroByte => 0,
            Self::Multipart {
                part_size,
                part_count,
            } => part_size.saturating_mul(part_count),
        }
    }

    pub const fn part_range(self, part_number: u64, size: u64) -> Option<(u64, u64)> {
        match self {
            Self::ZeroByte => None,
            Self::Multipart {
                part_size,
                part_count,
            } => {
                if part_number == 0 || part_number > part_count {
                    return None;
                }
                let start = match (part_number - 1).checked_mul(part_size) {
                    Some(start) => start,
                    None => return None,
                };
                let end = match part_number.checked_mul(part_size) {
                    Some(end) => {
                        if end < size {
                            end
                        } else {
                            size
                        }
                    }
                    None => size,
                };
                Some((start, end))
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileTooLargeReason {
    ObjectSize,
    PartCount,
    ProxyPartCount,
}

#[cfg(test)]
impl FileTooLargeReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ObjectSize => "object_size",
            Self::PartCount => "part_count",
            Self::ProxyPartCount => "proxy_part_count",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PartPlanError {
    #[error("the declared file size exceeds the storage provider limit")]
    FileTooLarge {
        declared_bytes: u64,
        provider_max_bytes: u64,
        reason: FileTooLargeReason,
    },
    #[error("the storage provider profile cannot produce a part plan")]
    InvalidProfile,
}

#[cfg(test)]
impl PartPlanError {
    pub const fn code(self) -> &'static str {
        match self {
            Self::FileTooLarge { .. } => "FILE_TOO_LARGE",
            Self::InvalidProfile => "INTERNAL_ERROR",
        }
    }

    pub const fn reason(self) -> Option<FileTooLargeReason> {
        match self {
            Self::FileTooLarge { reason, .. } => Some(reason),
            Self::InvalidProfile => None,
        }
    }

    pub const fn declared_bytes(self) -> Option<u64> {
        match self {
            Self::FileTooLarge { declared_bytes, .. } => Some(declared_bytes),
            Self::InvalidProfile => None,
        }
    }

    pub const fn provider_max_bytes(self) -> Option<u64> {
        match self {
            Self::FileTooLarge {
                provider_max_bytes, ..
            } => Some(provider_max_bytes),
            Self::InvalidProfile => None,
        }
    }
}

pub fn ceil_div(value: u64, divisor: u64) -> u64 {
    value.div_ceil(divisor)
}

pub fn next_pow2_mib(bytes: u64) -> Option<u64> {
    let mib = ceil_div(bytes, MIB).max(1);
    match mib.checked_next_power_of_two() {
        Some(power) => power.checked_mul(MIB),
        None => None,
    }
}

fn usable_parts(profile: &ProfileLimits) -> Result<u64, PartPlanError> {
    let max_parts = u64::from(profile.max_parts);
    let safety_margin = u64::from(profile.safety_margin);
    if safety_margin >= max_parts {
        return Err(PartPlanError::InvalidProfile);
    }
    Ok(max_parts - safety_margin)
}

fn known_length_max_part(profile: &ProfileLimits) -> Result<u64, PartPlanError> {
    if profile.max_part < MIN_PART_SIZE {
        return Err(PartPlanError::InvalidProfile);
    }
    Ok(profile.max_part)
}

#[cfg(test)]
pub fn plan_parts(size: u64, profile: &ProviderProfile) -> Result<PartPlan, PartPlanError> {
    plan_parts_with_limits(size, &profile.limits())
}

pub fn plan_parts_with_limits(
    size: u64,
    profile: &ProfileLimits,
) -> Result<PartPlan, PartPlanError> {
    if size > profile.max_object {
        return Err(PartPlanError::FileTooLarge {
            declared_bytes: size,
            provider_max_bytes: profile.max_object,
            reason: FileTooLargeReason::ObjectSize,
        });
    }

    if size == 0 {
        return Ok(PartPlan::ZeroByte);
    }

    let usable = usable_parts(profile)?;
    let max_part = known_length_max_part(profile)?;
    let required = ceil_div(size, usable);
    let part_size = match next_pow2_mib(required) {
        Some(candidate) => candidate.clamp(MIN_PART_SIZE, max_part),
        None => max_part,
    };
    let part_count = ceil_div(size, part_size);

    if part_count > usable {
        let capacity = max_part.saturating_mul(usable).min(profile.max_object);
        return Err(PartPlanError::FileTooLarge {
            declared_bytes: size,
            provider_max_bytes: capacity,
            reason: FileTooLargeReason::PartCount,
        });
    }

    Ok(PartPlan::Multipart {
        part_size,
        part_count,
    })
}

pub fn proxy_ceiling_bytes(profile: &ProfileLimits) -> Result<u64, PartPlanError> {
    PROXY_PART_SIZE
        .checked_mul(usable_parts(profile)?)
        .map(|ceiling| ceiling.min(profile.max_object))
        .ok_or(PartPlanError::InvalidProfile)
}

pub fn proxy_admit(size: u64, profile: &ProfileLimits) -> Result<(), PartPlanError> {
    if size > profile.max_object {
        return Err(PartPlanError::FileTooLarge {
            declared_bytes: size,
            provider_max_bytes: profile.max_object,
            reason: FileTooLargeReason::ObjectSize,
        });
    }
    if size == 0 {
        return Ok(());
    }
    let ceiling = proxy_ceiling_bytes(profile)?;
    if size > ceiling {
        return Err(PartPlanError::FileTooLarge {
            declared_bytes: size,
            provider_max_bytes: ceiling,
            reason: FileTooLargeReason::ProxyPartCount,
        });
    }
    Ok(())
}
