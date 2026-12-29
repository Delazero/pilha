# Pilha

Bateria do mouse, do controle, do fone e de outros aparelhos sem fio na bandeja do Windows.

![Painel de silhuetas, lista compacta e configurações do Pilha](docs/telas.png)

## O que faz

- Mostra a carga no ícone ao lado do relógio: só a mais baixa ou todas em barrinhas.
- Abre um painel com todos os aparelhos, em silhuetas ou em lista compacta.
- Avisa uma vez por descarga quando a bateria chega a 10%, 15%, 20% ou 30%.
- Guarda a última leitura dos aparelhos desconectados.
- Pode iniciar com o Windows.

O Pilha não acessa a internet e não envia comandos de escrita aos aparelhos. Sem leitura válida, ele mostra "–" em vez de estimar.

## Aparelhos

| Aparelho | Conexão |
|---|---|
| Attack Shark X11 | Receptor 2,4 GHz ou cabo |
| DualSense e DualSense Edge | USB ou Bluetooth |
| Fones, caixas, mouses, teclados e outros | Bluetooth, se informarem a bateria ao Windows |
| Qualquer aparelho com bateria no padrão HID | Receptor, USB ou Bluetooth |

Os dois últimos casos não dependem da marca: basta o aparelho usar o padrão. A leitura pelo padrão HID foi testada só com simulações, ainda sem um aparelho real.

Muitos mouses, teclados e fones com receptor próprio, como os da Logitech e da Razer, só informam a bateria depois de receber um comando do fabricante. O Pilha não envia comandos, então eles não aparecem por esse receptor. Se o aparelho também tiver Bluetooth, tente por ele. O controle do Xbox com receptor ou cabo informa apenas níveis, sem porcentagem, e também não aparece.

- O DualSense informa a carga em degraus de 10 pontos: 5%, 15%, 25%...
- Por Bluetooth, o DualSense pode começar em um modo simples, sem bateria. Nesse caso, o Pilha lê um relatório que muda o controle para o modo completo. Se algum jogo estranhar, desligue e ligue o controle.
- O X11 não envia nada enquanto dorme. O painel mantém a última leitura e mostra quando ela foi feita.

## Baixar

Baixe o `pilha.exe` na [versão mais recente](https://github.com/Delazero/pilha/releases/latest), coloque-o em uma pasta fixa e abra. Ele roda no Windows de 64 bits (x64), foi testado no Windows 11 e não precisa de instalação.

O Windows pode mostrar um alerta na primeira vez: veja [O Windows mostra um alerta ao abrir](#o-windows-mostra-um-alerta-ao-abrir).

## Compilar

Você precisa do [Rust](https://rustup.rs) 1.88 ou mais novo e das ferramentas de compilação C++ do Visual Studio.

```powershell
git clone https://github.com/Delazero/pilha.git
cd pilha
cargo build --release
```

O executável fica em `target\release\pilha.exe`.

## Usar

- **Clique esquerdo no ícone:** abre ou fecha o painel.
- **Clique direito no ícone:** Atualizar agora, Configurações e Sair.
- **Teclado, com o painel aberto:** Tab, Enter ou Espaço, setas para rolar e Esc para fechar.

`pilha.exe --listar` mostra no terminal as leituras e os bytes recebidos, o que ajuda a investigar um aparelho que não aparece. `pilha.exe --licencas` mostra as licenças de terceiros.

### O ícone não aparece

O Windows pode escondê-lo na setinha ao lado do relógio. Arraste-o de lá para a barra ou, no Windows 11, ative o Pilha em Configurações > Personalização > Barra de tarefas > Outros ícones da bandeja do sistema.

### O aviso não aparece

Veja se o "Não incomodar" do Windows está ligado. Ele impede que as notificações apareçam na tela.

### O Windows mostra um alerta ao abrir

O executável não tem assinatura digital, então o SmartScreen pode mostrar "O Windows protegeu o computador". Se você baixou o Pilha deste repositório ou o compilou, clique em **Mais informações** e em **Executar assim mesmo**.

## Onde ficam os dados

As configurações e a última leitura ficam em `%APPDATA%\Pilha`. Para remover o Pilha, desligue "Iniciar com o Windows", saia do app e apague o executável e essa pasta.

## Desenvolver

```powershell
cargo test
cargo clippy --all-targets -- -D warnings
```

## Licença

O Pilha é distribuído sob a [licença MIT](LICENSE).

Ele usa a fonte Outfit e adapta partes do projeto BatTray. Os avisos estão em [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).
