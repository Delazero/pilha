//! Configurações do usuário, em `config.json`.

use std::io;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};

pub const LIMITES: [u8; 4] = [10, 15, 20, 30];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Visual {
    Silhuetas,
    ListaCompacta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bandeja {
    MaisBaixo,
    Barrinhas,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub visual: Visual,
    pub bandeja: Bandeja,
    /// Porcentagem do aviso; sempre um dos `LIMITES`.
    #[serde(deserialize_with = "limite_valido")]
    pub limite: u8,
    pub mostrar_desconectados: bool,
    pub iniciar_com_windows: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            visual: Visual::Silhuetas,
            bandeja: Bandeja::MaisBaixo,
            limite: 15,
            mostrar_desconectados: true,
            iniciar_com_windows: false,
        }
    }
}

fn limite_valido<'de, D: Deserializer<'de>>(entrada: D) -> Result<u8, D::Error> {
    let limite = u8::deserialize(entrada)?;
    if LIMITES.contains(&limite) {
        Ok(limite)
    } else {
        Err(serde::de::Error::custom("limite fora das opções"))
    }
}

impl Config {
    /// Arquivo ausente ou corrompido volta ao padrão.
    pub fn carregar(pasta: &Path) -> Self {
        ler_json(&pasta.join("config.json")).unwrap_or_default()
    }

    pub fn salvar(&self, pasta: &Path) -> io::Result<()> {
        gravar_json(&pasta.join("config.json"), self)
    }
}

/// `%APPDATA%\Pilha`
pub fn pasta_padrao() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|appdata| PathBuf::from(appdata).join("Pilha"))
}

pub(crate) fn ler_json<T: DeserializeOwned>(caminho: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(caminho).ok()?).ok()
}

/// Grava em um arquivo ao lado e troca, para uma queda no meio não corromper o original.
pub(crate) fn gravar_json<T: Serialize>(caminho: &Path, valor: &T) -> io::Result<()> {
    if let Some(pasta) = caminho.parent() {
        std::fs::create_dir_all(pasta)?;
    }
    let temporario = caminho.with_extension("json.tmp");
    std::fs::write(&temporario, serde_json::to_vec_pretty(valor)?)?;
    std::fs::rename(&temporario, caminho)
}

#[cfg(test)]
pub(crate) mod testes {
    use super::*;

    /// Pasta temporária própria do teste, apagada no fim.
    pub struct Pasta(pub PathBuf);

    impl Pasta {
        pub fn nova(nome: &str) -> Self {
            let pasta =
                std::env::temp_dir().join(format!("pilha-teste-{}-{nome}", std::process::id()));
            std::fs::create_dir_all(&pasta).unwrap();
            Self(pasta)
        }
    }

    impl Drop for Pasta {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn ausente_ou_corrompida_volta_ao_padrao() {
        let pasta = Pasta::nova("config-corrompida");
        assert_eq!(Config::carregar(&pasta.0), Config::default());
        for conteudo in [
            &b""[..],
            b"{\"limite\": 2",
            b"null",
            b"{\"limite\": 17}",
            b"{\"visual\": \"outro\"}",
            &[0xFF, 0x00, 0x12],
        ] {
            std::fs::write(pasta.0.join("config.json"), conteudo).unwrap();
            assert_eq!(Config::carregar(&pasta.0), Config::default());
        }
    }

    #[test]
    fn salva_e_carrega() {
        let pasta = Pasta::nova("config-salva");
        let config = Config {
            visual: Visual::ListaCompacta,
            bandeja: Bandeja::Barrinhas,
            limite: 30,
            mostrar_desconectados: false,
            iniciar_com_windows: true,
        };
        config.salvar(&pasta.0).unwrap();
        config.salvar(&pasta.0).unwrap();
        assert_eq!(Config::carregar(&pasta.0), config);
    }

    #[test]
    fn campo_ausente_usa_o_padrao_sem_perder_os_outros() {
        let pasta = Pasta::nova("config-parcial");
        std::fs::write(pasta.0.join("config.json"), "{\"limite\": 20}").unwrap();
        let esperada = Config {
            limite: 20,
            ..Default::default()
        };
        assert_eq!(Config::carregar(&pasta.0), esperada);
    }
}
