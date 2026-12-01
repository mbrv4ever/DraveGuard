fn main() {
    // eigen icoon in de .exe (geen standaard Windows-icoon)
    embed_resource::compile("icoon.rc", embed_resource::NONE).manifest_optional().unwrap();
}
