//! Modelo comum a todos os aparelhos.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tipo {
    Mouse,
    Controle,
    Fone,
    Caixa,
    Teclado,
    Celular,
    Outro,
}

impl Tipo {
    pub fn texto(self) -> &'static str {
        match self {
            Tipo::Mouse => "Mouse",
            Tipo::Controle => "Controle",
            Tipo::Fone => "Fone",
            Tipo::Caixa => "Caixa de som",
            Tipo::Teclado => "Teclado",
            Tipo::Celular => "Celular",
            Tipo::Outro => "Outro aparelho",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Conexao {
    Receptor,
    Usb,
    Bluetooth,
}

impl Conexao {
    pub fn texto(self) -> &'static str {
        match self {
            Conexao::Receptor => "Receptor 2,4 GHz",
            Conexao::Usb => "USB",
            Conexao::Bluetooth => "Bluetooth",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Carga {
    Descarregando,
    Carregando,
    Cheio,
    /// Ligado na energia, mas o aparelho não confirma carga completa.
    EnergiaExterna,
    Desconhecida,
}

impl Carga {
    pub fn na_energia(self) -> bool {
        matches!(
            self,
            Carga::Carregando | Carga::Cheio | Carga::EnergiaExterna
        )
    }

    pub fn texto(self) -> &'static str {
        match self {
            Carga::Descarregando => "descarregando",
            Carga::Carregando => "carregando",
            Carga::Cheio => "cheio",
            Carga::EnergiaExterna => "na energia, sem confirmar carga completa",
            Carga::Desconhecida => "não informado",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Leitura {
    pub porcentagem: u8,
    pub carga: Carga,
}

#[derive(Debug, Clone)]
pub struct Aparelho {
    /// Identifica o aparelho entre execuções e entre cabo e sem fio.
    pub id: String,
    pub nome: String,
    pub tipo: Tipo,
    pub conexao: Conexao,
    pub conectado: bool,
    /// Só existe quando a leitura é válida e atual.
    pub leitura: Option<Leitura>,
    /// Conectado, mas em silêncio (mouse dormindo): a última leitura continua valendo.
    pub dormindo: bool,
    pub container: Option<String>,
    /// Último pacote HID recebido, mesmo que não tenha sido aceito.
    pub bytes: Option<Vec<u8>>,
    pub observacoes: Vec<String>,
}

impl Aparelho {
    /// Aparelhos de outros tipos (celular, teclado...) só interessam se informarem bateria.
    pub fn relevante(&self) -> bool {
        self.leitura.is_some()
            || matches!(
                self.tipo,
                Tipo::Mouse | Tipo::Controle | Tipo::Fone | Tipo::Caixa
            )
    }
}
