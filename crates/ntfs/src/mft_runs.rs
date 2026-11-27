//! Data runs of `$MFT` itself. A fragmented MFT keeps its later runs in extension
//! records, which record 0 names in its `$ATTRIBUTE_LIST`. Those records sit inside
//! the MFT, so each one is reached through the runs already known. The list is
//! followed until every piece is known, or the scan fails loudly.

use std::{
    collections::BTreeMap,
    io::{Read, Seek, SeekFrom},
};

use crate::{AttributeList, BootSector, NtfsError, Record, parse_record, runlist::Run};

const ATTR_DATA: u32 = 0x80;
/// Record 0 is `$MFT` itself. Extension records of `$MFT` point back to it.
const MFT_RECORD: u64 = 0;

/// Returns every run of the unnamed `$DATA` of `$MFT`, in VCN order. Follows the
/// attribute list when record 0 has one.
pub fn resolve_mft_runs<R: Read + Seek>(
    source: &mut R,
    boot: BootSector,
    sector: usize,
    record0: &Record,
) -> Result<Vec<Run>, NtfsError> {
    let own = record0
        .data_runs
        .clone()
        .ok_or(NtfsError::Corrupt("$MFT has no data runs"))?;
    let list = match &record0.attribute_list {
        AttributeList::Absent => return Ok(own),
        AttributeList::NonResident => {
            return Err(NtfsError::Unsupported(
                "$MFT attribute list is stored in clusters",
            ));
        }
        AttributeList::Resident(list) => list,
    };

    let record_size =
        usize::try_from(boot.record_size).map_err(|_| NtfsError::BadBootSector("record size"))?;
    // Pieces of the unnamed `$DATA`, keyed by their starting VCN. Record 0 holds the first.
    let mut pieces: BTreeMap<u64, Vec<Run>> = BTreeMap::new();
    pieces.insert(record0.data_lowest_vcn, own);

    let mut pending: Vec<u64> = list
        .iter()
        .filter(|piece| piece.attr_type == ATTR_DATA && !piece.named)
        .map(|piece| piece.segment)
        .filter(|segment| *segment != MFT_RECORD)
        .collect();
    pending.sort_unstable();
    pending.dedup();

    while !pending.is_empty() {
        let mapped = mapped_runs(&pieces);
        let mut waiting = Vec::new();
        let mut progressed = false;
        for segment in pending {
            let Some(offset) = locate(&mapped, segment, record_size, boot.cluster_size) else {
                waiting.push(segment);
                continue;
            };
            let mut buf = vec![0u8; record_size];
            source.seek(SeekFrom::Start(offset))?;
            source.read_exact(&mut buf)?;
            let piece = parse_record(&mut buf, sector)?
                .ok_or(NtfsError::Corrupt("$MFT extension record"))?;
            if !piece.in_use || piece.base != MFT_RECORD {
                return Err(NtfsError::Corrupt(
                    "$MFT attribute list names a record that is not its piece",
                ));
            }
            let runs = piece
                .data_runs
                .ok_or(NtfsError::Corrupt("$MFT piece has no data runs"))?;
            pieces.insert(piece.data_lowest_vcn, runs);
            progressed = true;
        }
        if !progressed {
            return Err(NtfsError::Unsupported(
                "$MFT extension records lie outside the mapped part of the MFT",
            ));
        }
        pending = waiting;
    }

    let mut runs = Vec::new();
    let mut next_vcn: u64 = 0;
    for (vcn, piece_runs) in pieces {
        if vcn != next_vcn {
            return Err(NtfsError::Corrupt("$MFT runs have a gap"));
        }
        for run in piece_runs {
            next_vcn += run.clusters;
            runs.push(run);
        }
    }
    Ok(runs)
}

/// Every run known so far, as `(starting VCN, run)`, in VCN order.
fn mapped_runs(pieces: &BTreeMap<u64, Vec<Run>>) -> Vec<(u64, Run)> {
    let mut out = Vec::new();
    for (vcn, runs) in pieces {
        let mut start = *vcn;
        for run in runs {
            out.push((start, *run));
            start += run.clusters;
        }
    }
    out
}

/// Byte offset on the volume of MFT record `segment`, if all of its bytes lie in one
/// mapped, non-sparse run.
fn locate(mapped: &[(u64, Run)], segment: u64, record_size: usize, cluster: u64) -> Option<u64> {
    let byte = segment.checked_mul(record_size as u64)?;
    let vcn = byte / cluster;
    let within = byte % cluster;
    mapped.iter().find_map(|(start, run)| {
        let lcn = run.lcn?;
        let offset = vcn.checked_sub(*start)?;
        if offset >= run.clusters {
            return None;
        }
        let bytes_left = (run.clusters - offset) * cluster - within;
        (bytes_left >= record_size as u64).then(|| (lcn + offset) * cluster + within)
    })
}
