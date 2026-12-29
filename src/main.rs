// Sem janela de console: o app vive na bandeja.
#![windows_subsystem = "windows"]

use std::process::ExitCode;

use pilha::leitura;
use pilha::modelo::{Aparelho, Tipo};
use pilha::ui::app;
use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};

/// Acompanha o executável mesmo quando ele é distribuído sozinho.
const LICENCAS: &str = include_str!("../THIRD_PARTY_LICENSES.md");

fn main() -> ExitCode {
    let argumentos: Vec<String> = std::env::args().skip(1).collect();
    if argumentos.is_empty() {
        return match app::executar() {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        };
    }

    // Usa o terminal de onde o comando foi chamado, se houver.
    let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    if argumentos == ["--listar"] {
        listar();
        return ExitCode::SUCCESS;
    }
    if argumentos == ["--licencas"] {
        println!("{LICENCAS}");
        return ExitCode::SUCCESS;
    }
    eprintln!(
        "Uso: pilha              abre na bandeja\n     \
         pilha --listar     mostra as leituras\n     \
         pilha --licencas   mostra as licenças de terceiros"
    );
    ExitCode::FAILURE
}

fn listar() {
    println!("Lendo os aparelhos (até 10 segundos)...\n");
    let (mut aparelhos, omitidos): (Vec<_>, Vec<_>) = leitura::ler_todos()
        .into_iter()
        .partition(Aparelho::relevante);
    aparelhos.sort_by_key(|aparelho| match aparelho.tipo {
        Tipo::Mouse => 0,
        Tipo::Controle => 1,
        Tipo::Fone => 2,
        Tipo::Caixa => 3,
        _ => 4,
    });
    if aparelhos.is_empty() {
        println!("Nenhum aparelho encontrado.\n");
    }
    for aparelho in &aparelhos {
        mostrar(aparelho);
    }
    if !omitidos.is_empty() {
        let nomes: Vec<&str> = omitidos.iter().map(|a| a.nome.as_str()).collect();
        println!(
            "Outros aparelhos Bluetooth pareados, sem bateria informada: {}",
            nomes.join(", ")
        );
    }
}

fn mostrar(aparelho: &Aparelho) {
    println!("{} ({})", aparelho.nome, aparelho.tipo.texto());
    let situacao = if aparelho.conectado {
        ""
    } else {
        " (desconectado)"
    };
    println!("  Conexão:  {}{situacao}", aparelho.conexao.texto());
    match aparelho.leitura {
        Some(leitura) => {
            println!("  Bateria:  {}%", leitura.porcentagem);
            println!("  Carga:    {}", leitura.carga.texto());
        }
        None => println!("  Bateria:  – (sem leitura)"),
    }
    if let Some(bytes) = &aparelho.bytes {
        for (indice, linha) in bytes.chunks(16).enumerate() {
            let hexa: Vec<String> = linha.iter().map(|byte| format!("{byte:02X}")).collect();
            let rotulo = if indice == 0 { "Bytes:" } else { "" };
            println!("  {rotulo:<9} {:>3}: {}", indice * 16, hexa.join(" "));
        }
    }
    for observacao in &aparelho.observacoes {
        println!("  Obs.:     {observacao}");
    }
    println!();
}
