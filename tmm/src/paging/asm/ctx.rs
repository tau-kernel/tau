use core::cell::{RefCell, RefMut};

use crate::{
    MemError,
    arch::Mapper,
    bitmap::VirtualMemoryManager,
    corelocal::{CoreLocal, NoDefaultInit},
    mem_err,
    paging::{
        Large, Page, heapless::HeaplessAllocator, map::LocalMemoryMapper,
        recursive::RecursivePageTable,
    },
    region::RegionManager,
};

pub struct CoreContext {
    pub(crate) mapper: RecursivePageTable<'static>,
    pub(crate) vmm: Option<VirtualMemoryManager<'static>>,
    pub(crate) rm: Option<RegionManager<HeaplessAllocator>>,
    pub(crate) scratch_page: Page<Large>,
}

impl CoreContext {
    pub(crate) fn bootstrap(
        mapper: RecursivePageTable<'static>,
        scratch_page: Page<Large>,
    ) -> Self {
        Self {
            mapper,
            vmm: None,
            rm: None,
            scratch_page,
        }
    }
}

static CONTEXTS: CoreLocal<RefCell<CoreContext>, NoDefaultInit> = CoreLocal::new(NoDefaultInit);

pub(crate) fn current() -> Result<RefMut<'static, CoreContext>, MemError> {
    CONTEXTS
        .try_get()
        .map(|ads| ads.borrow_mut())
        .ok_or(mem_err!(Uninit("core context")))
}

pub(crate) fn init_current(ctx: CoreContext) -> Option<()> {
    let mut ctx = Some(ctx);
    CONTEXTS.get_with_inline(|_cid| RefCell::new(ctx.take().unwrap()));
    if ctx.is_none() {
        return Some(());
    }

    None
}
