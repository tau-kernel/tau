//! A helper struct for iterating over memory map entries and calculating the total usable memory.
use core::fmt::Debug;
use core::{mem, ops, slice};

use arrayvec::ArrayVec;
use cake::limine::memory_map::EntryType;
use cake::log::error;

use crate::paging::primitives::{FrameClass, PhysRange};
use crate::paging::{
    Address, FragmentManager, FragmentSize, Frame, FullManager, MemoryFragment, MemoryRange,
    PhysAddr,
};
use crate::phys_map::{PhysMemMap, PhysMemType};
use crate::{MemError, align};

const MAX_FRAGMENTS: usize = 0x40;

/// A helper struct for iterating over memory map entries and calculating the total usable memory.
#[derive(Debug)]
pub struct EntryWalker {
    /// The underlying entries provided from Limine
    pub entries: PhysMemMap,
    current: PhysRange,
    current_idx: usize,
    fragments: ArrayVec<PhysRange, MAX_FRAGMENTS>,
}

impl EntryWalker {
    /// Creates a new `EntryWalker` with the given slice of memory map entries.
    ///
    /// # Safety
    ///
    /// The caller must ensure that the provided memory map entries are valid and that the layout described by the entries remains valid for the lifetime of the `EntryWalker`.
    pub unsafe fn new(memory_map: PhysMemMap) -> Result<Self, MemError> {
        let (current_idx, current) = memory_map
            .iter()
            .enumerate()
            .find(|(i, e)| e.ty == PhysMemType::Usable)
            .ok_or(MemError::OutOfMemory)?;

        let current = *current;

        Ok(Self {
            entries: memory_map,
            current: current.range,
            current_idx,
            fragments: ArrayVec::new(),
        })
    }

    /// Returns the amount of usable memory in bytes.
    pub fn usable_memory(&self) -> u64 {
        let mut total = 0;
        for entry in &*self.entries {
            if matches!(
                entry.ty,
                PhysMemType::Usable
                    | PhysMemType::BootloaderReclaimable
                    | PhysMemType::AcpiReclaimable
            ) {
                total += entry.range.size()
            }
        }
        total
    }

    fn current_region(&self) -> Result<PhysRange, MemError> {
        if self.current_idx >= self.entries.len() {
            return Err(MemError::OutOfMemory);
        }

        Ok(self.current)
    }

    fn advance_region(&mut self) -> Result<PhysRange, MemError> {
        if self.current.size() != 0 {
            let idx = self
                .fragments
                .binary_search_by_key(&self.current.start(), |v| v.start());
            match idx {
                Ok(_) => unreachable!("regions should never overlap"),
                Err(idx) => self.fragments.insert(idx, self.current),
            }
        }
        self.current_idx += 1;
        while self.current_idx < self.entries.len() {
            let entry = self.entries[self.current_idx];
            if entry.ty == PhysMemType::Usable {
                self.current = entry.range;
                return Ok(self.current);
            }
            self.current_idx += 1;
        }

        Err(MemError::OutOfMemory)
    }

    fn fragment_for<S: FragmentSize>(&mut self) -> Option<Frame<S>> {
        if self.fragments.is_empty() {
            return None;
        }

        if self.fragments.last().unwrap().size() < S::SIZE {
            return None;
        }

        for i in 0..self.fragments.len() {
            let fragment = self.fragments[i];
            let (aligned_base, offset) = match fragment.align_up_to::<S>() {
                Some(aligned) => (
                    aligned.start(),
                    (aligned.start() - fragment.start()).as_u64(),
                ),
                None => continue,
            };
            let new_base = aligned_base + S::SIZE;
            let new_length = fragment.size() - S::SIZE - offset;

            if new_length == 0 {
                self.fragments.remove(i);
            } else {
                self.fragments[i] = MemoryRange::new_len(new_base, new_length);
            }
            return Some(Frame::from_start_address(aligned_base).unwrap());
        }
        None
    }

    /// Returns an iterator over the used regions of memory.
    pub fn used_regions(&self) -> UsedRegions<'_> {
        UsedRegions::new(self)
    }

    /// Allocates a frame of the given size from the available memory regions.
    pub fn allocate_for<S: FragmentSize>(&mut self) -> Result<Frame<S>, MemError> {
        self.allocate_fragment()
    }
}

/// An iterator over the used regions of memory.
#[derive(Debug)]
pub struct UsedRegions<'a> {
    walker: &'a EntryWalker,
    partial: Option<PhysRange>,
    index: usize,
}

impl<'a> UsedRegions<'a> {
    /// Creates a new `UsedRegions` iterator for the given `EntryWalker`.
    pub fn new(walker: &'a EntryWalker) -> Self {
        let partial = match walker.current_region() {
            Ok(region) => {
                let full = walker.entries[walker.current_idx];
                Some(PhysRange::new_len(
                    full.range.start(),
                    (region.start() - full.range.start()).as_u64(),
                ))
            }
            Err(_) => None,
        };
        Self {
            walker,
            index: 0,
            partial,
        }
    }
}

impl Iterator for UsedRegions<'_> {
    type Item = PhysRange;

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(partial) = self.partial.take() {
            return Some(partial);
        }

        while self.index < self.walker.current_idx {
            let entry = self.walker.entries[self.index];
            self.index += 1;
            if entry.ty == PhysMemType::Usable {
                return Some(entry.range);
            }
        }

        None
    }
}

unsafe impl<S> FragmentManager<Frame<S>, S> for EntryWalker
where
    S: FragmentSize,
{
    fn allocate_fragment(&mut self) -> Result<Frame<S>, MemError> {
        // Check if we have any fragments that can fit the requested size
        if let Some(frame) = self.fragment_for::<S>() {
            return Ok(frame);
        }

        let region = self.current_region()?;
        let (aligned, offset) = match region.align_up_to::<S>() {
            Some(aligned) => (aligned.start(), (aligned.start() - region.start()).as_u64()),
            None => {
                self.advance_region()?;
                return self.allocate_fragment();
            }
        };

        let new_base = aligned + S::SIZE;
        let new_length = region.size() - S::SIZE - offset;
        if new_length == 0 {
            // It's important that we tell the walker that this region is now fully used, so we can advance to the next one.
            self.current.truncate(0);
            // We don't care if the walker runs out of usable regions, since it doesn't affect us.
            let _ = self.advance_region();
        } else {
            self.current = PhysRange::new_len(new_base, new_length);
        }

        Ok(Frame::from_start_address(aligned).unwrap())
    }

    fn deallocate_fragment(&mut self, _primitive: Frame<S>) {
        // We don't need to do anything here since the EntryWalker is only used for initial bootstrapping and we won't be deallocating any frames during that process, but we need to implement this method to satisfy the PrimitiveRangeManager trait.
        error!("EntryWalker<{}>::deallocate_range called", S::NAME);
    }
}

impl FullManager<FrameClass> for EntryWalker {}

#[cfg(test)]
mod tests {
    use cake::limine::memory_map::EntryType;

    use crate::{
        MemError,
        arch::{L1_PAGE_SIZE, L2_PAGE_SIZE, L3_PAGE_SIZE},
        entry_walker::{EntryWalker, MemoryRegion},
        paging::{
            Address, FragmentManager, Frame, FullManager, Large, Medium, MemoryFragment, PhysAddr,
            Small, limine::LimineEntry,
        },
    };

    #[test]
    fn test_region_alignment() {
        use super::*;

        fn test<S: FragmentSize>(base: u64, length: u64, expected: Option<(u64, u64)>) {
            let region = MemoryRegion { base, length };
            let result = region.align_for_with_offset::<S>();
            match (result, expected) {
                (Some((aligned, offset)), Some((expected_aligned, expected_offset))) => {
                    assert_eq!(aligned.as_u64(), expected_aligned);
                    assert_eq!(offset, expected_offset);
                }
                (None, None) => {}
                _ => panic!(
                    "Expected {:?} but got {:?} for base: {:#x}, length: {:#x}",
                    expected, result, base, length
                ),
            }
        }

        test::<Small>(L1_PAGE_SIZE, L1_PAGE_SIZE, Some((L1_PAGE_SIZE, 0)));
        test::<Small>(
            L1_PAGE_SIZE + 1,
            L1_PAGE_SIZE * 2,
            Some((L1_PAGE_SIZE * 2, L1_PAGE_SIZE - 1)),
        );
        test::<Small>(L1_PAGE_SIZE, L1_PAGE_SIZE - 1, None);
        test::<Medium>(L2_PAGE_SIZE, L2_PAGE_SIZE, Some((L2_PAGE_SIZE, 0)));
        test::<Medium>(
            L2_PAGE_SIZE + 1,
            L2_PAGE_SIZE * 2,
            Some((L2_PAGE_SIZE * 2, L2_PAGE_SIZE - 1)),
        );
        test::<Medium>(L2_PAGE_SIZE + 1, L2_PAGE_SIZE, None);
        test::<Large>(L3_PAGE_SIZE, L3_PAGE_SIZE, Some((L3_PAGE_SIZE, 0)));
        test::<Large>(
            L3_PAGE_SIZE + 1,
            L3_PAGE_SIZE * 2,
            Some((L3_PAGE_SIZE * 2, L3_PAGE_SIZE - 1)),
        );
        test::<Large>(L3_PAGE_SIZE + 1, L3_PAGE_SIZE, None);
    }

    fn create_entries(entries: &[(u64, u64, EntryType)]) -> Vec<LimineEntry> {
        entries
            .iter()
            .map(|&(base, length, entry_type)| LimineEntry {
                base,
                length,
                entry_type,
            })
            .collect()
    }

    #[test]
    fn test_walker_usable_memory() {
        let entries = create_entries(&[
            (0x1000, 0x1000, EntryType::USABLE),
            (0x2000, 0x1000, EntryType::RESERVED),
            (0x3000, 0x1000, EntryType::USABLE),
            (0x4000, 0x1000, EntryType::ACPI_RECLAIMABLE),
            (0x5000, 0x1000, EntryType::BOOTLOADER_RECLAIMABLE),
            (0x6000, 0x1000, EntryType::KERNEL_AND_MODULES),
        ]);
        let walker = unsafe { EntryWalker::from_limine_entries(&entries).unwrap() };
        assert_eq!(walker.usable_memory(), 0x4000);
    }

    #[test]
    fn test_walker_allocate_basic_oom() {
        let entries = create_entries(&[
            (0x1000, 0x1000, EntryType::USABLE),
            (0x2000, 0x1000, EntryType::RESERVED),
            (0x3000, 0x1000, EntryType::USABLE),
        ]);
        let mut walker = unsafe { EntryWalker::from_limine_entries(&entries).unwrap() };

        let frame1: Frame<Small> = walker.allocate_for().unwrap();
        assert_eq!(frame1.start_address().as_u64(), 0x1000);

        let frame2: Frame<Small> = walker.allocate_for().unwrap();
        assert_eq!(frame2.start_address().as_u64(), 0x3000);

        assert_eq!(walker.allocate_for::<Small>(), Err(MemError::OutOfMemory));
    }

    #[test]
    fn test_walker_allocate_higher_alignment() {
        let entries = create_entries(&[
            (0x1000, 0x3000, EntryType::USABLE),
            (L2_PAGE_SIZE, L2_PAGE_SIZE, EntryType::USABLE),
            (L2_PAGE_SIZE * 2 + 0x2000, 0x1000, EntryType::USABLE),
        ]);
        let mut walker = unsafe { EntryWalker::from_limine_entries(&entries).unwrap() };

        let frame1: Frame<Small> = walker.allocate_for().unwrap();
        assert_eq!(frame1.start_address().as_u64(), 0x1000);

        let frame2: Frame<Medium> = walker.allocate_for().unwrap();
        assert_eq!(frame2.start_address().as_u64(), L2_PAGE_SIZE);

        let frame3: Frame<Small> = walker.allocate_for().unwrap();
        assert_eq!(frame3.start_address().as_u64(), 0x2000);

        let frame4: Frame<Small> = walker.allocate_for().unwrap();
        assert_eq!(frame4.start_address().as_u64(), 0x3000);

        let frame5: Frame<Small> = walker.allocate_for().unwrap();
        assert_eq!(frame5.start_address().as_u64(), L2_PAGE_SIZE * 2 + 0x2000);

        assert_eq!(walker.allocate_for::<Medium>(), Err(MemError::OutOfMemory));
    }

    #[test]
    fn test_walker_used_regions() {
        let entries = create_entries(&[
            (0x1000, 0x1000, EntryType::USABLE),
            (0x2000, 0x1000, EntryType::RESERVED),
            (0x3000, 0x2000, EntryType::USABLE),
            (0x5000, 0x1000, EntryType::ACPI_RECLAIMABLE),
        ]);
        let mut walker = unsafe { EntryWalker::from_limine_entries(&entries).unwrap() };

        assert_eq!(
            walker.allocate_for::<Small>(),
            Ok(Frame::from_start_address(PhysAddr::new(0x1000)).unwrap())
        );
        assert_eq!(
            walker.allocate_for::<Small>(),
            Ok(Frame::from_start_address(PhysAddr::new(0x3000)).unwrap())
        );

        let used_regions: Vec<MemoryRegion> = walker.used_regions().collect();
        println!("Used regions: {:?}", used_regions);
        assert_eq!(used_regions.len(), 2);
        assert!(used_regions.contains(&MemoryRegion {
            base: 0x1000,
            length: 0x1000
        }));
        assert!(used_regions.contains(&MemoryRegion {
            base: 0x3000,
            length: 0x1000
        }));
    }
}
