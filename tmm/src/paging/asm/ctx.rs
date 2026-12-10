use core::cell::{RefCell, RefMut};

use crate::{
    MemError,
    bitmap::VirtualMemoryManager,
    corelocal::{CoreLocal, NoDefaultInit},
    mem_err,
    paging::{Large, Page, heapless::HeaplessAllocator, recursive::RecursivePageTable},
    region::RegionManager,
};

pub struct CoreContext {
    pub(crate) mapper: RecursivePageTable<'static>,
    pub(crate) vmm: Option<VirtualMemoryManager<'static>>,
    pub(crate) rm: RegionManager<HeaplessAllocator>,
    pub(crate) scratch_page: Page<Large>,
}

impl CoreContext {
    pub(crate) fn bootstrap(
        mapper: RecursivePageTable<'static>,
        scratch_page: Page<Large>,
        rm: RegionManager<HeaplessAllocator>,
    ) -> Self {
        Self {
            mapper,
            vmm: None,
            rm,
            scratch_page,
        }
    }
}

static CONTEXTS: CoreLocal<RefCell<CoreContext>, NoDefaultInit> = CoreLocal::new(NoDefaultInit);

#[track_caller]
pub(crate) fn current() -> Result<RefMut<'static, CoreContext>, MemError> {
    match CONTEXTS.try_get() {
        Some(rfc) => Ok(rfc.borrow_mut()),
        None => mem_err!(Err Uninit("mm context")),
    }
}

pub(crate) fn init_current(ctx: CoreContext) -> Option<()> {
    let mut ctx = Some(ctx);
    CONTEXTS.get_with_inline(|_cid| RefCell::new(ctx.take().unwrap()));
    if ctx.is_none() {
        return Some(());
    }

    None
}
