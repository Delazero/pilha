//! Leitura em segundo plano, fora da thread da interface.

use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::estado::Estado;
use crate::leitura;
use crate::modelo::Aparelho;
use crate::nucleo::{self, Aviso, Item};

enum Pedido {
    Atualizar,
    DispositivosMudaram,
    Limite(u8),
}

#[derive(Debug, Clone)]
pub struct Publicacao {
    pub itens: Vec<Item>,
    pub avisos: Vec<Aviso>,
}

#[derive(Clone, Copy)]
struct Tempos {
    intervalo: Duration,
    /// Espera depois de um dispositivo mudar, para agrupar os eventos do Windows.
    agrupar: Duration,
}

const TEMPOS: Tempos = Tempos {
    intervalo: Duration::from_secs(3 * 60),
    agrupar: Duration::from_secs(2),
};

/// Controla a thread de leitura, que termina quando este valor é descartado.
pub struct Monitor(Sender<Pedido>);

impl Monitor {
    /// Lê ao iniciar, a cada 3 minutos e quando pedido. `publicar` roda na thread de leitura.
    pub fn iniciar(
        pasta: PathBuf,
        limite: u8,
        publicar: impl Fn(Publicacao) + Send + 'static,
    ) -> Self {
        Self::com(pasta, limite, TEMPOS, leitura::ler_todos, publicar)
    }

    fn com(
        pasta: PathBuf,
        mut limite: u8,
        tempos: Tempos,
        ler: impl Fn() -> Vec<Aparelho> + Send + 'static,
        publicar: impl Fn(Publicacao) + Send + 'static,
    ) -> Self {
        let (envio, pedidos) = mpsc::channel();
        thread::spawn(move || {
            let mut estado = Estado::carregar(&pasta);
            let mut proxima = Instant::now();
            // Última leitura feita e a hora dela.
            let mut ultima: Option<(Vec<Aparelho>, u64)> = None;
            loop {
                // Com o prazo vencido, ainda devolve primeiro os pedidos na fila. Assim, vários
                // pedidos feitos durante uma leitura viram uma leitura só.
                match pedidos.recv_timeout(proxima.saturating_duration_since(Instant::now())) {
                    Ok(Pedido::Atualizar) => {
                        proxima = Instant::now();
                        continue;
                    }
                    Ok(Pedido::DispositivosMudaram) => {
                        proxima = proxima.min(Instant::now() + tempos.agrupar);
                        continue;
                    }
                    // Reavalia o que já foi lido, para a mudança valer na hora.
                    Ok(Pedido::Limite(novo)) => limite = novo,
                    Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) => {
                        ultima = Some((ler(), agora()));
                        proxima = Instant::now() + tempos.intervalo;
                    }
                }
                let Some((aparelhos, hora)) = &ultima else {
                    continue;
                };
                let salvo = estado.clone();
                let (itens, avisos) = nucleo::aplicar(&mut estado, aparelhos, limite, *hora);
                if estado != salvo {
                    // Sem disco, o app segue com o estado em memória.
                    let _ = estado.salvar(&pasta);
                }
                publicar(Publicacao { itens, avisos });
            }
        });
        Self(envio)
    }

    pub fn atualizar(&self) {
        self.pedir(Pedido::Atualizar);
    }

    pub fn dispositivos_mudaram(&self) {
        self.pedir(Pedido::DispositivosMudaram);
    }

    pub fn mudar_limite(&self, limite: u8) {
        self.pedir(Pedido::Limite(limite));
    }

    fn pedir(&self, pedido: Pedido) {
        // Só falha se a thread já terminou.
        let _ = self.0.send(pedido);
    }
}

fn agora() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |tempo| tempo.as_secs())
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::config::testes::Pasta;
    use crate::modelo::{Carga, Conexao, Leitura, Tipo};
    use std::sync::mpsc::Receiver;

    const ESPERA: Duration = Duration::from_secs(5);
    const SILENCIO: Duration = Duration::from_millis(400);

    fn mouse() -> Aparelho {
        Aparelho {
            id: "mouse".into(),
            nome: "Mouse".into(),
            tipo: Tipo::Mouse,
            conexao: Conexao::Receptor,
            conectado: true,
            leitura: Some(Leitura {
                porcentagem: 25,
                carga: Carga::Descarregando,
            }),
            dormindo: false,
            container: None,
            bytes: None,
            observacoes: Vec::new(),
        }
    }

    fn iniciar(pasta: &Pasta, intervalo: Duration) -> (Monitor, Receiver<Publicacao>) {
        let (envio, saida) = mpsc::channel();
        let tempos = Tempos {
            intervalo,
            agrupar: Duration::from_millis(100),
        };
        let monitor = Monitor::com(
            pasta.0.clone(),
            15,
            tempos,
            || vec![mouse()],
            move |publicacao| {
                let _ = envio.send(publicacao);
            },
        );
        (monitor, saida)
    }

    #[test]
    fn le_ao_iniciar_salva_e_repete_no_intervalo() {
        let pasta = Pasta::nova("monitor-intervalo");
        let (monitor, saida) = iniciar(&pasta, Duration::from_millis(50));
        for _ in 0..3 {
            assert_eq!(saida.recv_timeout(ESPERA).unwrap().itens.len(), 1);
        }
        assert!(Estado::carregar(&pasta.0).aparelhos.contains_key("mouse"));
        // Descartar o monitor encerra a thread, que solta o canal.
        drop(monitor);
        while saida.recv_timeout(ESPERA).is_ok() {}
        assert_eq!(
            saida.recv_timeout(ESPERA).unwrap_err(),
            RecvTimeoutError::Disconnected
        );
    }

    #[test]
    fn agrupa_eventos_de_dispositivo() {
        let pasta = Pasta::nova("monitor-eventos");
        let (monitor, saida) = iniciar(&pasta, Duration::from_secs(3600));
        saida.recv_timeout(ESPERA).unwrap();
        for _ in 0..10 {
            monitor.dispositivos_mudaram();
        }
        saida.recv_timeout(ESPERA).unwrap();
        assert!(saida.recv_timeout(SILENCIO).is_err());
    }

    #[test]
    fn mudar_o_limite_reavalia_na_hora() {
        let pasta = Pasta::nova("monitor-limite");
        let (monitor, saida) = iniciar(&pasta, Duration::from_secs(3600));
        assert!(saida.recv_timeout(ESPERA).unwrap().avisos.is_empty());
        monitor.mudar_limite(30);
        assert_eq!(saida.recv_timeout(ESPERA).unwrap().avisos.len(), 1);
        monitor.atualizar();
        assert!(saida.recv_timeout(ESPERA).unwrap().avisos.is_empty());
    }
}
