use std::io::Read;
fn main() {
    let mut s = String::new();
    std::io::stdin().read_to_string(&mut s).unwrap();
    match qmlfmt::format_source(&s, &Default::default()) {
        Ok(o) => print!("{o}"),
        Err(e) => println!("ERR {e}"),
    }
}
