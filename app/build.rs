// Links Lua 5.4 into luacast, with lua.c: the functions extensions.rs calls it through.

fn main() {
    println!("cargo:rerun-if-changed=lua.c");
    let lua = lua_src::Build::new().build(lua_src::Lua54);
    cc::Build::new().file("lua.c").include(lua.include_dir()).compile("luacast_lua");
    lua.print_cargo_metadata();
    println!("cargo:rustc-link-lib=framework=CoreFoundation");
}
