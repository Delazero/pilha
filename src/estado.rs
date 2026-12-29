//! Última leitura válida de cada aparelho, em `estado.json`.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::{gravar_json, ler_json};
use crate::modelo::{Conexao, Leitura, Tipo};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Registro {
    pub nome: String,
    pub tipo: Tipo,
    pub conexao: Conexao,
    pub leitura: Leitura,
    /// Segundos desde 1970 (UTC).
    pub hora: u64,
    /// Já houve aviso nesta descarga. Fica salvo para reiniciar o app não repetir o aviso.
    #[serde(default)]
    pub avisado: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Estado {
    pub aparelhos: BTreeMap<String, Registro>,
}

impl Estado {
    /// Arquivo ausente ou corrompido vira um estado vazio.
    pub fn carregar(pasta: &Path) -> Self {
        let mut estado: Self = ler_json(&pasta.join("estado.json")).unwrap_or_default();
        estado
            .aparelhos
            .retain(|_, registro| registro.leitura.porcentagem <= 100);
        estado
    }

    pub fn salvar(&self, pasta: &Path) -> io::Result<()> {
        gravar_json(&pasta.join("estado.json"), self)
    }
}
