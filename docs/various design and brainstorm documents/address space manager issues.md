# once again i am asking for your intellectual support

okay so this is like 3 problems coming together:

1. the Mounted/Inactive/no prefix AddressSpace is too general
2. The address space should only be built once, to switch out of the bootstrap table. 
3. stuff needs to actually be per-core
4. a lot of the state shared between all the AddressSpaces is repeated

when i designed it i went "oh yeah processes will all habe their own page structures." this isn't really ideal. that's a LOT of memory to upkeep. So, the new idea is just swapping in or out the lower half, maybe even just having a pml4 with the lower half occupied vs not. This creates an issue though. We don't really need address space building because we only will have the one limine gives us that's only for bootstrapping, vs our nice organized recursive mapping that should stay alive during all of kernel execution. We need a way to build that page structure, then switch into it..

This is more complicated than 

however. i made a mistake implementing this: a GIANT commit with 3 billion changes..

## the initial idea


- [ ] step    0: plum regionmanager into AddressSpace so we can reserve regions in tmm
- [x] step   -2: add remove_region to region manager
- [ ] step   -1: remove most of the init config, use regions instead 
- [ ] step -1.1: memory_map! should be able to be core local
- [ ] step    1: delete InactiveAddressSpace, MountedAddressSpace -> BootstrapASB or smth
- [ ] step    ?: AddressSpaceContext type

...

okay. that's. so many changes. at this point is it worth just redesigning the whole asm interface? this stuff collapses into a giant change, so maybe it's best to just start from scratch again at least when it comes to address space stuff..

okay so like, the stuff each address space needs is p simple

1. it's root table cr3
4. a mapper

both the region manager and virtual memory manager should be shared by all address spaces on the local core. each core has it's own set of vmm/rm that's only mapped locally. Other 


