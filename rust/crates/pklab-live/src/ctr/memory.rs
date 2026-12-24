use crate::bytes::u32_at;

pub type Span = (u32, usize);

pub trait Memory {
    fn read(&mut self, spans: &[Span]) -> Vec<Option<Vec<u8>>>;
    fn write(&mut self, address: u32, data: &[u8]) -> bool;
}

pub(super) fn exactly(
    memory: &mut dyn Memory,
    spans: &[Span],
) -> impl Iterator<Item = Option<Vec<u8>>> {
    let sizes: Vec<usize> = spans.iter().map(|(_, size)| *size).collect();
    let mut found = memory.read(spans).into_iter();
    sizes
        .into_iter()
        .map(move |size| found.next().flatten().filter(|raw| raw.len() == size))
}

pub(super) fn block(memory: &mut dyn Memory, address: u32, size: usize) -> Option<Vec<u8>> {
    exactly(memory, &[(address, size)]).next().flatten()
}

pub(super) fn word(memory: &mut dyn Memory, address: u32) -> u32 {
    let raw = block(memory, address, 4);
    raw.and_then(|raw| u32_at(&raw, 0)).unwrap_or_default()
}

pub(super) fn store(memory: &mut dyn Memory, address: u32, data: &[u8]) -> bool {
    memory.write(address, data) && block(memory, address, data.len()).as_deref() == Some(data)
}
