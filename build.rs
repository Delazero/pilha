//! Coloca nome, versão e ícone no executável.

fn main() {
    println!("cargo:rerun-if-changed=assets/pilha.ico");
    winresource::WindowsResource::new()
        .set_icon("assets/pilha.ico")
        .set("ProductName", "Pilha")
        .set("FileDescription", "Pilha")
        .set_language(0x0416) // português do Brasil
        .compile()
        .expect("falha ao compilar os recursos do executável");
}
