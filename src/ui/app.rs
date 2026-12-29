//! Janela do painel, ícone na bandeja e menu.
//!
//! Uma única janela faz tudo. As mensagens do Windows podem chegar uma dentro da outra (mostrar
//! a janela já envia WM_ACTIVATE, por exemplo), então nenhum `borrow` fica aberto durante uma
//! chamada que possa gerar mensagens.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{
    COLORREF, ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, CreateBitmap, DeleteObject, GetMonitorInfoW,
    HMONITOR, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromRect,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, GetSystemMetricsForDpi,
    MDT_EFFECTIVE_DPI, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VIRTUAL_KEY,
    VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LBUTTON, VK_NEXT, VK_PRIOR, VK_RBUTTON, VK_RETURN,
    VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::Shell::{
    ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETTASKBARPOS, APPBARDATA, NIF_ICON, NIF_INFO,
    NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_WARNING, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NIM_SETVERSION, NIN_BALLOONUSERCLICK, NIN_SELECT, NOTIFY_ICON_MESSAGE, NOTIFYICON_VERSION_4,
    NOTIFYICONDATAW, NOTIFYICONIDENTIFIER, SHAppBarMessage, Shell_NotifyIconGetRect,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

use super::configuracoes::Configuracoes;
use super::desenho::{Recursos, Superficie};
use super::pagina::{Alvo, Pagina};
use super::painel::{self, Vista};
use super::{icone, textos};
use crate::config::{self, Config};
use crate::inicio;
use crate::monitor::{Monitor, Publicacao};
use crate::nucleo::{Aviso, Item};

const CLASSE: PCWSTR = w!("PilhaPainel");
const ID_ICONE: u32 = 1;

const WM_ICONE: u32 = WM_APP + 1;
const WM_PUBLICACAO: u32 = WM_APP + 2;
/// Outra instância pediu para mostrar o painel.
const WM_MOSTRAR: u32 = WM_APP + 3;

/// NIN_KEYSELECT não existe na crate: é NIN_SELECT com o bit de teclado.
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
const DBT_DEVNODES_CHANGED: usize = 0x0007;

const DISTANCIA_BARRA: f32 = 12.0;
const DISTANCIA_LATERAL: f32 = 16.0;

const MENU_ATUALIZAR: usize = 1;
const MENU_CONFIGURACOES: usize = 2;
const MENU_SAIR: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Aberta {
    Painel,
    Configuracoes,
}

struct App {
    janela: HWND,
    recursos: Recursos,
    pasta: PathBuf,
    config: RefCell<Config>,
    monitor: Monitor,
    publicacoes: Receiver<Publicacao>,
    /// `None` até a primeira leitura terminar.
    itens: RefCell<Option<Vec<Item>>>,
    icone: Cell<HICON>,
    aberto: Cell<bool>,
    pagina: Cell<Aberta>,
    rolagem: Cell<f32>,
    escala: Cell<f32>,
    /// Altura do painel aberto, em px a 100%.
    altura: Cell<f32>,
    sobre: Cell<Option<Alvo>>,
    foco: Cell<Option<Alvo>>,
    /// Quando o painel fechou por um clique no próprio ícone, para o clique não o reabrir.
    fechado_pelo_icone: Cell<Option<Instant>>,
    barra_recriada: u32,
}

/// Roda o app até o usuário sair. Se já houver uma instância, só mostra o painel dela.
pub fn executar() -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // A alça fica aberta até o processo terminar.
        let trava = CreateMutexW(None, false, w!("Local\\Pilha"));
        if trava.is_ok() && GetLastError() == ERROR_ALREADY_EXISTS {
            mostrar_outra_instancia();
            return Ok(());
        }

        let instancia = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(procedimento),
            hInstance: instancia.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASSE,
            ..Default::default()
        });
        let janela = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            CLASSE,
            w!("Pilha"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instancia.into()),
            None,
        )?;

        let pasta = config::pasta_padrao().unwrap_or_else(|| PathBuf::from("Pilha"));
        let config = Config::carregar(&pasta);
        let (envio, publicacoes) = mpsc::channel();
        let alvo = janela.0 as isize;
        let monitor = Monitor::iniciar(pasta.clone(), config.limite, move |publicacao| {
            if envio.send(publicacao).is_ok() {
                let janela = HWND(alvo as *mut _);
                let _ = PostMessageW(Some(janela), WM_PUBLICACAO, WPARAM(0), LPARAM(0));
            }
        });
        let app = Box::new(App {
            janela,
            recursos: Recursos::novos()?,
            pasta,
            config: RefCell::new(config),
            monitor,
            publicacoes,
            itens: RefCell::new(None),
            icone: Cell::default(),
            aberto: Cell::new(false),
            pagina: Cell::new(Aberta::Painel),
            rolagem: Cell::new(0.0),
            escala: Cell::new(1.0),
            altura: Cell::new(0.0),
            sobre: Cell::new(None),
            foco: Cell::new(None),
            fechado_pelo_icone: Cell::new(None),
            barra_recriada: RegisterWindowMessageW(w!("TaskbarCreated")),
        });
        // Vive até o fim do laço de mensagens, que é quem usa o ponteiro.
        SetWindowLongPtrW(janela, GWLP_USERDATA, &raw const *app as isize);
        app.atualizar_icone(NIM_ADD);
        inicio::corrigir_caminho();
        app.conferir_inicio();

        let mut mensagem = MSG::default();
        while GetMessageW(&mut mensagem, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&mensagem);
            DispatchMessageW(&mensagem);
        }
        Ok(())
    }
}

/// A outra instância pode ainda estar criando a janela, por isso as tentativas.
fn mostrar_outra_instancia() {
    for _ in 0..20 {
        if let Ok(janela) = unsafe { FindWindowW(CLASSE, None) } {
            unsafe {
                let mut processo = 0;
                GetWindowThreadProcessId(janela, Some(&mut processo));
                let _ = AllowSetForegroundWindow(processo);
                let _ = PostMessageW(Some(janela), WM_MOSTRAR, WPARAM(0), LPARAM(0));
            }
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

extern "system" fn procedimento(
    janela: HWND,
    mensagem: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        let app = GetWindowLongPtrW(janela, GWLP_USERDATA) as *const App;
        if let Some(app) = app.as_ref()
            && let Some(resposta) = app.tratar(mensagem, wparam, lparam)
        {
            return resposta;
        }
        DefWindowProcW(janela, mensagem, wparam, lparam)
    }
}

impl App {
    fn tratar(&self, mensagem: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        match mensagem {
            WM_ICONE => self.evento_do_icone(wparam, lparam),
            WM_PUBLICACAO => {
                let mut avisos = Vec::new();
                for publicacao in self.publicacoes.try_iter() {
                    self.itens.replace(Some(publicacao.itens));
                    avisos.extend(publicacao.avisos);
                }
                self.atualizar_icone(NIM_MODIFY);
                self.avisar(&avisos);
                self.redesenhar();
            }
            WM_MOSTRAR => self.abrir(Aberta::Painel),
            WM_DEVICECHANGE if wparam.0 == DBT_DEVNODES_CHANGED => {
                self.monitor.dispositivos_mudaram();
                return Some(LRESULT(1));
            }
            WM_ACTIVATE if wparam.0 & 0xFFFF == WA_INACTIVE as usize => {
                if self.aberto.get() {
                    let pelo_icone = self.cursor_apertando_o_icone();
                    self.fechado_pelo_icone.set(pelo_icone.then(Instant::now));
                    self.fechar();
                }
            }
            WM_KEYDOWN => self.tecla(VIRTUAL_KEY(wparam.0 as u16)),
            WM_MOUSEMOVE => {
                let (x, y) = self.ponto(lparam);
                self.passar_mouse(self.alvo_em(x, y));
            }
            WM_MOUSELEAVE => self.passar_mouse(None),
            WM_LBUTTONUP => {
                let (x, y) = self.ponto(lparam);
                if let Some(alvo) = self.alvo_em(x, y) {
                    self.foco.set(None);
                    self.acionar(alvo);
                }
            }
            WM_MOUSEWHEEL => {
                let passos = f32::from((wparam.0 >> 16) as u16 as i16) / WHEEL_DELTA as f32;
                self.rolar(self.rolagem.get() - passos * 60.0);
            }
            // Mudou a escala, a resolução, a barra de tarefas ou o tema.
            WM_DPICHANGED | WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
                self.atualizar_icone(NIM_MODIFY);
                self.redesenhar();
                return None;
            }
            WM_CLOSE => self.fechar(),
            WM_DESTROY => unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &self.dados_do_icone());
                PostQuitMessage(0);
            },
            _ if mensagem == self.barra_recriada => self.atualizar_icone(NIM_ADD),
            _ => return None,
        }
        Some(LRESULT(0))
    }

    // Ícone e menu

    fn dados_do_icone(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.janela,
            uID: ID_ICONE,
            ..Default::default()
        }
    }

    fn atualizar_icone(&self, acao: NOTIFY_ICON_MESSAGE) {
        let itens = icone::itens_do_icone(self.itens.borrow().as_deref().unwrap_or_default());
        let modo = self.config.borrow().bandeja;
        let dica = if self.itens.borrow().is_none() {
            "Pilha: lendo os aparelhos…".to_string()
        } else {
            textos::dica(&itens)
        };
        unsafe {
            let dpi = Barra::atual().map_or(96, |barra| barra.dpi);
            let tamanho = GetSystemMetricsForDpi(SM_CXSMICON, dpi).max(16);
            let novo = icone::desenhar(&self.recursos, &itens, modo, tamanho, barra_clara())
                .and_then(|superficie| criar_icone(&superficie));

            let mut dados = self.dados_do_icone();
            dados.uFlags = NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
            dados.uCallbackMessage = WM_ICONE;
            copiar_texto(&mut dados.szTip, &dica);
            if let Ok(novo) = novo {
                dados.uFlags |= NIF_ICON;
                dados.hIcon = novo;
            }
            let aceito = Shell_NotifyIconW(acao, &dados).as_bool();
            // Se o ícone se perdeu (o Explorer reiniciou, por exemplo), adiciona de novo.
            if !aceito && acao == NIM_MODIFY {
                let _ = Shell_NotifyIconW(NIM_ADD, &dados);
            }
            if !aceito || acao == NIM_ADD {
                dados.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                let _ = Shell_NotifyIconW(NIM_SETVERSION, &dados);
            }
            if let Ok(novo) = novo {
                destruir_icone(self.icone.replace(novo));
            }
        }
    }

    fn evento_do_icone(&self, wparam: WPARAM, lparam: LPARAM) {
        match lparam.0 as u32 & 0xFFFF {
            NIN_SELECT | NIN_KEYSELECT => {
                let recem_fechado = self
                    .fechado_pelo_icone
                    .take()
                    .is_some_and(|hora| hora.elapsed() < Duration::from_secs(1));
                if self.aberto.get() {
                    self.fechar();
                } else if !recem_fechado {
                    self.abrir(Aberta::Painel);
                }
            }
            NIN_BALLOONUSERCLICK => self.abrir(Aberta::Painel),
            WM_CONTEXTMENU => {
                let x = i32::from(wparam.0 as u16 as i16);
                let y = i32::from((wparam.0 >> 16) as u16 as i16);
                self.menu_do_icone(x, y);
            }
            _ => {}
        }
    }

    fn cursor_apertando_o_icone(&self) -> bool {
        unsafe {
            let identificador = NOTIFYICONIDENTIFIER {
                cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
                hWnd: self.janela,
                uID: ID_ICONE,
                ..Default::default()
            };
            let mut cursor = POINT::default();
            let (Ok(area), Ok(())) = (
                Shell_NotifyIconGetRect(&identificador),
                GetCursorPos(&mut cursor),
            ) else {
                return false;
            };
            let apertado =
                |tecla: VIRTUAL_KEY| GetAsyncKeyState(i32::from(tecla.0)) as u16 & 0x8000 != 0;
            let dentro = (area.left..area.right).contains(&cursor.x)
                && (area.top..area.bottom).contains(&cursor.y);
            dentro && (apertado(VK_LBUTTON) || apertado(VK_RBUTTON))
        }
    }

    fn menu_do_icone(&self, x: i32, y: i32) {
        let escolha = unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            let _ = AppendMenuW(menu, MF_STRING, MENU_ATUALIZAR, w!("Atualizar agora"));
            let _ = AppendMenuW(menu, MF_STRING, MENU_CONFIGURACOES, w!("Configurações"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(menu, MF_STRING, MENU_SAIR, w!("Sair"));
            // Sem o foco, o menu não fecharia ao clicar fora.
            let _ = SetForegroundWindow(self.janela);
            let escolha = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                x,
                y,
                None,
                self.janela,
                None,
            );
            let _ = PostMessageW(Some(self.janela), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
            escolha.0 as usize
        };
        match escolha {
            MENU_ATUALIZAR => self.monitor.atualizar(),
            MENU_CONFIGURACOES => self.abrir(Aberta::Configuracoes),
            MENU_SAIR => unsafe {
                let _ = DestroyWindow(self.janela);
            },
            _ => {}
        }
    }

    /// Uma notificação só, mesmo com vários aparelhos: a seguinte substituiria a anterior.
    fn avisar(&self, avisos: &[Aviso]) {
        if avisos.is_empty() {
            return;
        }
        let mut dados = self.dados_do_icone();
        dados.uFlags = NIF_INFO;
        dados.dwInfoFlags = NIIF_WARNING;
        copiar_texto(&mut dados.szInfoTitle, "Pilha");
        copiar_texto(&mut dados.szInfo, &textos::aviso(avisos));
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &dados);
        }
    }

    /// Muda a configuração na hora e salva.
    fn configurar(&self, mudar: impl FnOnce(&mut Config)) {
        mudar(&mut self.config.borrow_mut());
        // Sem disco, a mudança vale até o app fechar.
        let _ = self.config.borrow().salvar(&self.pasta);
        self.atualizar_icone(NIM_MODIFY);
        self.redesenhar();
    }

    /// O registro é quem manda: o usuário pode desligar o início pelo Gerenciador de Tarefas.
    fn conferir_inicio(&self) {
        let ligado = inicio::ligado();
        if self.config.borrow().iniciar_com_windows != ligado {
            self.configurar(|config| config.iniciar_com_windows = ligado);
        }
    }

    // Painel

    fn abrir(&self, pagina: Aberta) {
        self.aberto.set(true);
        self.mostrar_pagina(pagina);
        unsafe {
            let _ = ShowWindow(self.janela, SW_SHOW);
            let _ = SetForegroundWindow(self.janela);
        }
        self.monitor.atualizar();
    }

    fn mostrar_pagina(&self, pagina: Aberta) {
        self.pagina.set(pagina);
        self.rolagem.set(0.0);
        self.foco.set(None);
        self.sobre.set(None);
        if pagina == Aberta::Configuracoes {
            self.conferir_inicio();
        }
        self.redesenhar();
    }

    fn fechar(&self) {
        self.aberto.set(false);
        unsafe {
            let _ = ShowWindow(self.janela, SW_HIDE);
        }
    }

    fn com_pagina<T>(&self, usar: impl FnOnce(&dyn Pagina) -> T) -> T {
        let config = self.config.borrow().clone();
        let (rolagem, sobre, foco) = (self.rolagem.get(), self.sobre.get(), self.foco.get());
        if self.pagina.get() == Aberta::Configuracoes {
            return usar(&Configuracoes {
                config: &config,
                rolagem,
                sobre,
                foco,
            });
        }
        let itens = self.itens.borrow();
        let ordenados = painel::ordenar(
            config.visual,
            itens.as_deref().unwrap_or_default(),
            config.mostrar_desconectados,
        );
        let agora = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |tempo| tempo.as_secs());
        usar(&Vista {
            visual: config.visual,
            itens: &ordenados,
            lendo: itens.is_none(),
            agora: textos::hora_local(agora),
            rolagem,
            sobre,
            foco,
        })
    }

    fn redesenhar(&self) {
        if !self.aberto.get() {
            return;
        }
        let Some(barra) = Barra::atual() else {
            return;
        };
        let escala = barra.dpi as f32 / 96.0;
        let limite = altura_disponivel(&barra, escala);
        let (largura, altura, maxima) = self.com_pagina(|pagina| {
            let (largura, total) = pagina.tamanho(&self.recursos);
            let altura = total.min(limite);
            (
                largura,
                altura,
                pagina.rolagem_maxima(&self.recursos, altura),
            )
        });
        self.escala.set(escala);
        self.altura.set(altura);
        self.rolagem.set(self.rolagem.get().clamp(0.0, maxima));

        let tamanho = SIZE {
            cx: (largura * escala).round() as i32,
            cy: (altura * escala).round() as i32,
        };
        let desenhada = self.com_pagina(|pagina| {
            self.recursos
                .desenhar(tamanho.cx, tamanho.cy, escala, |tela| {
                    pagina.desenhar(tela, altura)
                })
        });
        let Ok(superficie) = desenhada else {
            return;
        };
        let posicao = posicionar(&barra, tamanho, escala);
        unsafe {
            let _ = UpdateLayeredWindow(
                self.janela,
                None,
                Some(&posicao),
                Some(&tamanho),
                Some(superficie.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                }),
                ULW_ALPHA,
            );
        }
    }

    fn rolar(&self, destino: f32) {
        let maxima =
            self.com_pagina(|pagina| pagina.rolagem_maxima(&self.recursos, self.altura.get()));
        let destino = destino.clamp(0.0, maxima);
        if destino != self.rolagem.replace(destino) {
            self.redesenhar();
        }
    }

    fn acionar(&self, alvo: Alvo) {
        match alvo {
            Alvo::Atualizar => {
                // Volta a "Lendo os aparelhos…" para o clique ter resposta visível.
                self.itens.replace(None);
                self.foco.set(None);
                self.redesenhar();
                self.monitor.atualizar();
            }
            Alvo::Configuracoes => self.mostrar_pagina(Aberta::Configuracoes),
            Alvo::VerPainel => self.mostrar_pagina(Aberta::Painel),
            Alvo::Visual(visual) => self.configurar(|c| c.visual = visual),
            Alvo::Bandeja(bandeja) => self.configurar(|c| c.bandeja = bandeja),
            Alvo::Limite(limite) => {
                self.configurar(|c| c.limite = limite);
                self.monitor.mudar_limite(limite);
            }
            Alvo::MostrarDesconectados => {
                self.configurar(|c| c.mostrar_desconectados = !c.mostrar_desconectados);
            }
            Alvo::IniciarComWindows => {
                // Se o registro recusar, a chave continua mostrando o estado real.
                let _ = inicio::ligar(!self.config.borrow().iniciar_com_windows);
                self.conferir_inicio();
            }
        }
    }

    // Entrada

    fn ponto(&self, lparam: LPARAM) -> (f32, f32) {
        let x = f32::from(lparam.0 as u16 as i16);
        let y = f32::from((lparam.0 >> 16) as u16 as i16);
        (x / self.escala.get(), y / self.escala.get())
    }

    fn alvo_em(&self, x: f32, y: f32) -> Option<Alvo> {
        self.com_pagina(|pagina| pagina.alvo_em(x, y, self.altura.get()))
    }

    fn passar_mouse(&self, alvo: Option<Alvo>) {
        if self.sobre.replace(alvo) == alvo {
            return;
        }
        unsafe {
            let mut evento = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.janela,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut evento);
        }
        self.redesenhar();
    }

    fn tecla(&self, tecla: VIRTUAL_KEY) {
        let rolagem = self.rolagem.get();
        match tecla {
            VK_ESCAPE => self.fechar(),
            VK_TAB => {
                let alvos = self.com_pagina(|pagina| pagina.alvos());
                let voltar = unsafe { GetKeyState(i32::from(VK_SHIFT.0)) } < 0;
                let atual = alvos.iter().position(|(a, _)| Some(*a) == self.foco.get());
                let proximo = match (atual, voltar) {
                    (None, false) => 0,
                    (None, true) => alvos.len() - 1,
                    (Some(i), false) => (i + 1) % alvos.len(),
                    (Some(i), true) => (i + alvos.len() - 1) % alvos.len(),
                };
                let alvo = alvos[proximo].0;
                self.foco.set(Some(alvo));
                let ajuste =
                    self.com_pagina(|pagina| pagina.ajuste_para_ver(alvo, self.altura.get()));
                self.rolagem.set(rolagem + ajuste);
                self.redesenhar();
            }
            VK_RETURN | VK_SPACE => {
                if let Some(alvo) = self.foco.get() {
                    let antes = self.pagina.get();
                    self.acionar(alvo);
                    // Quem navega por teclado não perde o foco ao trocar de tela.
                    if self.pagina.get() != antes {
                        let primeiro = self.com_pagina(|pagina| pagina.alvos()[0].0);
                        self.foco.set(Some(primeiro));
                        self.redesenhar();
                    }
                }
            }
            VK_UP => self.rolar(rolagem - 60.0),
            VK_DOWN => self.rolar(rolagem + 60.0),
            VK_PRIOR => self.rolar(rolagem - self.altura.get() * 0.8),
            VK_NEXT => self.rolar(rolagem + self.altura.get() * 0.8),
            VK_HOME => self.rolar(0.0),
            VK_END => self.rolar(f32::MAX),
            _ => {}
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        destruir_icone(self.icone.get());
    }
}

fn destruir_icone(icone: HICON) {
    if !icone.is_invalid() {
        unsafe {
            let _ = DestroyIcon(icone);
        }
    }
}

/// Copia para um campo de tamanho fixo, sempre terminado em zero.
fn copiar_texto(destino: &mut [u16], texto: &str) {
    let limite = destino.len() - 1;
    let mut usado = 0;
    // Caractere a caractere, para não cortar um par substituto ao meio.
    for letra in texto.chars() {
        if usado + letra.len_utf16() > limite {
            break;
        }
        usado += letra.encode_utf16(&mut destino[usado..]).len();
    }
    destino[usado] = 0;
}

fn criar_icone(superficie: &Superficie) -> Result<HICON> {
    // O Direct2D entrega cor pré-multiplicada; ícones usam cor direta.
    let mut pixels = superficie.pixels().to_vec();
    for pixel in pixels.chunks_exact_mut(4) {
        let alfa = u32::from(pixel[3]);
        for canal in &mut pixel[..3] {
            let direta = (u32::from(*canal) * 255 + alfa / 2).checked_div(alfa);
            *canal = direta.unwrap_or(0).min(255) as u8;
        }
    }
    let (largura, altura) = (superficie.largura, superficie.altura);
    // Máscara de 1 bit com linhas alinhadas a 16 bits. Com alfa na cor, ela não é usada.
    let mascara = vec![0u8; ((largura + 15) / 16 * 2 * altura) as usize];
    unsafe {
        let cor = CreateBitmap(largura, altura, 1, 32, Some(pixels.as_ptr() as *const _));
        let mascara = CreateBitmap(largura, altura, 1, 1, Some(mascara.as_ptr() as *const _));
        let icone = CreateIconIndirect(&ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mascara,
            hbmColor: cor,
        });
        let _ = DeleteObject(cor.into());
        let _ = DeleteObject(mascara.into());
        icone
    }
}

/// Tema da barra de tarefas. Sem o valor no registro, considera escura.
fn barra_clara() -> bool {
    let mut valor = 0u32;
    let mut tamanho = size_of::<u32>() as u32;
    let lido = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&raw mut valor as *mut _),
            Some(&mut tamanho),
        )
    };
    lido.is_ok() && valor != 0
}

/// Barra de tarefas principal, onde fica a bandeja.
struct Barra {
    area: RECT,
    borda: u32,
    monitor: RECT,
    dpi: u32,
}

impl Barra {
    fn atual() -> Option<Self> {
        unsafe {
            let mut dados = APPBARDATA {
                cbSize: size_of::<APPBARDATA>() as u32,
                ..Default::default()
            };
            if SHAppBarMessage(ABM_GETTASKBARPOS, &mut dados) == 0 {
                return None;
            }
            let monitor: HMONITOR = MonitorFromRect(&dados.rc, MONITOR_DEFAULTTOPRIMARY);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return None;
            }
            let (mut dpi, mut dpi_y) = (96, 96);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
            Some(Self {
                area: dados.rc,
                borda: dados.uEdge,
                monitor: info.rcMonitor,
                dpi,
            })
        }
    }
}

/// Maior altura do painel, em px a 100%.
fn altura_disponivel(barra: &Barra, escala: f32) -> f32 {
    let livre = match barra.borda {
        ABE_LEFT | ABE_RIGHT => barra.monitor.bottom - barra.monitor.top,
        ABE_TOP => barra.monitor.bottom - barra.area.bottom,
        _ => barra.area.top - barra.monitor.top,
    };
    livre as f32 / escala - 2.0 * DISTANCIA_LATERAL
}

/// Canto do painel: junto da bandeja, do lado de dentro da barra de tarefas.
fn posicionar(barra: &Barra, tamanho: SIZE, escala: f32) -> POINT {
    let da_barra = (DISTANCIA_BARRA * escala).round() as i32;
    let lateral = (DISTANCIA_LATERAL * escala).round() as i32;
    let direita = barra.monitor.right - lateral - tamanho.cx;
    let abaixo = barra.monitor.bottom - lateral - tamanho.cy;
    let (x, y) = match barra.borda {
        ABE_TOP => (direita, barra.area.bottom + da_barra),
        ABE_LEFT => (barra.area.right + da_barra, abaixo),
        ABE_RIGHT => (barra.area.left - da_barra - tamanho.cx, abaixo),
        _ => {
            debug_assert_eq!(barra.borda, ABE_BOTTOM);
            (direita, barra.area.top - da_barra - tamanho.cy)
        }
    };
    POINT { x, y }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn retangulo(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn painel_respeita_a_borda_e_o_monitor_da_barra() {
        let monitor = retangulo(1920, 0, 3840, 1080);
        let tamanho = SIZE { cx: 400, cy: 300 };
        for (borda, area, esperado) in [
            (ABE_BOTTOM, retangulo(1920, 1032, 3840, 1080), (3424, 720)),
            (ABE_TOP, retangulo(1920, 0, 3840, 48), (3424, 60)),
            (ABE_LEFT, retangulo(1920, 0, 1980, 1080), (1992, 764)),
            (ABE_RIGHT, retangulo(3780, 0, 3840, 1080), (3368, 764)),
        ] {
            let barra = Barra {
                area,
                borda,
                monitor,
                dpi: 96,
            };
            let ponto = posicionar(&barra, tamanho, 1.0);
            assert_eq!((ponto.x, ponto.y), esperado);
        }
    }

    #[test]
    fn distancias_acompanham_a_escala() {
        let barra = Barra {
            area: retangulo(0, 1008, 1920, 1080),
            borda: ABE_BOTTOM,
            monitor: retangulo(0, 0, 1920, 1080),
            dpi: 144,
        };
        let ponto = posicionar(&barra, SIZE { cx: 672, cy: 450 }, 1.5);
        assert_eq!((ponto.x, ponto.y), (1920 - 24 - 672, 1008 - 18 - 450));
        assert_eq!(altura_disponivel(&barra, 1.5), 640.0);
    }

    #[test]
    fn dica_longa_e_cortada_com_terminador() {
        let mut destino = [1u16; 5];
        copiar_texto(&mut destino, "abcdef");
        assert_eq!(destino, [97, 98, 99, 100, 0]);
        let mut destino = [1u16; 4];
        copiar_texto(&mut destino, "ab🔋");
        assert_eq!(destino[..3], [97, 98, 0]);
    }
}
