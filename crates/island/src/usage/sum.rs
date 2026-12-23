use std::collections::BTreeMap;
use std::ops::Range;

use chrono::NaiveDateTime;

use magic_island_domain::period::UsagePeriod;
use magic_island_domain::session::Provider;

use super::{
    ProviderUsage, TimeShare, Totals, TypeSplit, UsagePoint, UsageReport, UsageTotal,
    used_providers,
};

#[derive(Clone, Debug, PartialEq)]
pub struct ModelUsage {
    pub label: String,
    pub provider: Provider,
    pub usd: f64,
    pub processed_tokens: u64,
    pub split: TypeSplit,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UsageParts {
    pub period: UsagePeriod,
    pub complete: bool,
    pub points: Vec<UsagePoint>,
    pub models: Vec<ModelUsage>,
    pub cache_savings_usd: f64,
}

impl UsageReport {
    pub fn parts(&self) -> UsageParts {
        let models = self.models.iter().map(|model| ModelUsage {
            label: model.label.clone(),
            provider: model.provider,
            usd: model.usd,
            processed_tokens: model.processed_tokens,
            split: model.split,
        });
        UsageParts {
            period: self.period,
            complete: self.complete,
            points: self.points.clone(),
            models: models.collect(),
            cache_savings_usd: self.cache_savings_usd,
        }
    }
}

type Bucket = BTreeMap<Provider, UsageTotal>;

pub fn added_up(frame: &UsageReport, machines: &[&UsageParts]) -> UsageReport {
    let mut totals = Totals::default();
    for machine in machines {
        totals.cache_savings_usd += machine.cache_savings_usd;
        for model in &machine.models {
            totals.add_model(
                model.provider,
                model.label.clone(),
                model.usd,
                model.processed_tokens,
                &model.split,
            );
        }
    }
    let mut points = Vec::with_capacity(frame.points.len());
    let mut breakdown = Vec::new();
    for (place, bucket) in frame.points.iter().zip(filled_buckets(frame, machines)) {
        let providers = bucket.map(used_providers);
        if let Some(providers) = &providers {
            breakdown.push(time_share(place, providers));
            for used in providers {
                totals.add_used(used.provider, used.usd, used.processed_tokens, &used.split);
            }
        }
        points.push(UsagePoint {
            providers,
            start: place.start,
            start_local: place.start_local,
        });
    }
    let complete = machines.iter().all(|machine| machine.complete);
    totals.into_report(frame.period, points, breakdown, complete)
}

fn filled_buckets(frame: &UsageReport, machines: &[&UsageParts]) -> Vec<Option<Bucket>> {
    let mut buckets: Vec<Option<Bucket>> = frame.points.iter().map(|_| None).collect();
    for point in machines.iter().flat_map(|machine| &machine.points) {
        if let Some(providers) = &point.providers {
            fill(&mut buckets[places_of(frame, point)], providers);
        }
    }
    buckets
}

fn fill(same_moment: &mut [Option<Bucket>], providers: &[ProviderUsage]) {
    for bucket in same_moment.iter_mut() {
        bucket.get_or_insert_default();
    }
    if let Some(Some(bucket)) = same_moment.last_mut() {
        for used in providers {
            let total = bucket.entry(used.provider).or_default();
            total.add(used.usd, used.processed_tokens, &used.split);
        }
    }
}

fn places_of(frame: &UsageReport, point: &UsagePoint) -> Range<usize> {
    let begins = |place: &UsagePoint| bucket_moment(frame.period, place);
    let earliest = frame.points.first().map(begins);
    let moment = earliest.map_or(begins(point), |earliest| earliest.max(begins(point)));
    let end = frame
        .points
        .partition_point(|place| begins(place) <= moment);
    let start = frame.points[..end].last().map_or(0, |last| {
        frame
            .points
            .partition_point(|place| begins(place) < begins(last))
    });
    start..end
}

fn bucket_moment(period: UsagePeriod, point: &UsagePoint) -> NaiveDateTime {
    match period {
        UsagePeriod::Hours24 => point.start.naive_utc(),
        UsagePeriod::Days7 | UsagePeriod::Days30 => point.start_local.date().into(),
    }
}

fn time_share(place: &UsagePoint, providers: &[ProviderUsage]) -> TimeShare {
    let mut total = UsageTotal::default();
    for used in providers {
        total.add(used.usd, used.processed_tokens, &used.split);
    }
    TimeShare {
        start: place.start,
        start_local: place.start_local,
        usd: total.usd,
        processed_tokens: total.processed_tokens,
        split: total.split,
    }
}
