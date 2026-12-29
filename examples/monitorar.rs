//! Roda o monitor com os aparelhos reais: `cargo run --example monitorar -- PASTA SEGUNDOS`.

use std::time::Duration;

use pilha::config::Config;
use pilha::monitor::Monitor;

fn main() {
    let mut argumentos = std::env::args().skip(1);
    let pasta: std::path::PathBuf = argumentos.next().expect("informe a pasta do estado").into();
    let segundos = argumentos.next().and_then(|s| s.parse().ok()).unwrap_or(30);
    let limite = Config::carregar(&pasta).limite;
    let monitor = Monitor::iniciar(pasta, limite, |publicacao| println!("{publicacao:#?}"));
    std::thread::sleep(Duration::from_secs(segundos / 2));
    monitor.atualizar();
    std::thread::sleep(Duration::from_secs(segundos - segundos / 2));
}
