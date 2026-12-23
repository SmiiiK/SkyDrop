fn main() {
    // Sans cela, une icône modifiée seule ne serait pas reprise dans l'app.
    println!("cargo:rerun-if-changed=icons");
    tauri_build::build()
}
