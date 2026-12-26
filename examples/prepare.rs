//! Install or repair the same pinned model as the desktop application.
use sky_jarvis::model;
fn main() -> anyhow::Result<()> {
    let progress = std::cell::Cell::new(0);
    model::install(|f| {
        let percent = (f * 100.) as u32;
        if percent >= progress.get() + 5 {
            println!("{percent}%");
            progress.set(percent);
        }
    })?;
    println!("Parakeet v3 pronto.");
    Ok(())
}
