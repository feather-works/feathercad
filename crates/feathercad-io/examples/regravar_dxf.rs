//! Abre um desenho e o grava em DXF: `regravar_dxf <entrada> <saida.dxf> [r12]`. Diz o tempo, o tamanho e o que se perde.
//! Quem confere a saída com leitores de fora é `scripts/conferir_dxf.py`.
use feathercad_io::{abrir, gravar, Formato};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [entrada, saida, resto @ ..] = args.as_slice() else { panic!("uso: regravar_dxf <entrada> <saida.dxf> [r12]") };
    let formato = if resto.first().is_some_and(|r| r == "r12") { Formato::DxfR12 } else { Formato::Dxf };
    let doc = abrir(&std::fs::read(entrada).expect("ler")).expect("abrir").doc;
    // A menor de cinco: o resto é o que mais a máquina estava fazendo.
    let tempos = (0..5).map(|_| {
        let inicio = std::time::Instant::now();
        let g = gravar(&doc, formato).expect("gravar");
        (inicio.elapsed(), g)
    });
    let (tempo, g) = tempos.min_by_key(|t| t.0).expect("cinco voltas");
    std::fs::write(saida, &g.bytes).expect("escrever");
    println!("{} objetos, {:.1} ms, {} bytes, avisos {:?}", doc.entidades().len(), tempo.as_secs_f64() * 1000.0, g.bytes.len(), g.avisos);
}
