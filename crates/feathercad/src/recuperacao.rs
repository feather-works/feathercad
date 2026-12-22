//! Recuperação depois de uma queda: de minuto em minuto cada desenho com alteração por salvar ganha uma cópia `.fcdz` em
//! `<dados>/recuperacao/<execução>/` (só do usuário), nunca por cima do arquivo dele. Salvar ou fechar apaga a cópia; se
//! o app cair, a próxima abertura traz os desenhos de volta, sem arquivo e por salvar. Mesmo desenho do FeatherPDF.
//!
//! Cada execução tem a sua pasta, presa por uma trava (`File::try_lock`): duas janelas do app não mexem nas cópias uma da
//! outra, e só se recupera a pasta cuja trava está solta (a execução caiu).

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use feathercad_core::documento::Documento;

const TRAVA: &str = "trava";
/// Está na pasta recolhida até o app passar do primeiro segundo: se o próprio desenho derruba o app ao abrir, a próxima
/// execução pula a pasta (e avisa) em vez de cair para sempre.
const ABRINDO: &str = "abrindo";

/// A pasta desta execução e a trava aberta (fica presa enquanto o app roda).
static MINHA: Mutex<Option<(PathBuf, File)>> = Mutex::new(None);
/// Pastas de execuções que caíram, já lidas, com a trava presa (outra janela não as traz de novo): só somem quando as
/// cópias novas existem, ou quando os desenhos foram salvos ou fechados.
static RECOLHIDAS: Mutex<Vec<(PathBuf, File)>> = Mutex::new(Vec::new());
/// O app está fechando: uma gravação em segundo plano que termine depois apaga a pasta em vez de deixá-la.
static FECHANDO: AtomicBool = AtomicBool::new(false);

/// Um desenho a copiar, já solto do motor (a gravação corre fora da janela).
pub struct Copia {
    pub id: u64,
    pub versao: u64,
    pub nome: String,
    pub doc: Documento,
}

/// O que se gravou, `(id, versão)`, e o primeiro erro (se houve).
#[derive(Debug, Clone, Default)]
pub struct Gravadas {
    pub certas: Vec<(u64, u64)>,
    pub erro: Option<String>,
}

// Os testes do app não tocam na pasta de verdade (nem na uns dos outros).
fn base() -> Option<PathBuf> {
    if cfg!(test) { None } else { crate::arquivos::pasta_de_dados().map(|p| p.join("recuperacao")) }
}

/// Cria dentro de `base` a pasta de uma execução, só do usuário, com a trava presa.
fn criar_pasta(base: &Path) -> Result<(PathBuf, File), String> {
    let agora = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let pasta = base.join(format!("{}-{agora}", std::process::id()));
    std::fs::create_dir_all(&pasta).map_err(|e| e.to_string())?;
    let preparar = || -> std::io::Result<File> {
        #[cfg(unix)]
        for p in [base, pasta.as_path()] {
            std::fs::set_permissions(p, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
        }
        let trava = File::create(pasta.join(TRAVA))?;
        trava.try_lock()?;
        Ok(trava)
    };
    match preparar() {
        Ok(trava) => Ok((pasta, trava)),
        // Sem trava (disco de rede): a pasta sai, senão cada minuto deixaria uma nova.
        Err(e) => {
            let _ = std::fs::remove_dir_all(&pasta);
            Err(e.to_string())
        }
    }
}

fn minha_pasta(base: &Path) -> Result<PathBuf, String> {
    let mut minha = MINHA.lock().unwrap_or_else(|e| e.into_inner());
    if minha.is_none() {
        *minha = Some(criar_pasta(base)?);
    }
    Ok(minha.as_ref().map(|(p, _)| p.clone()).unwrap_or_default())
}

/// Grava as cópias (chamar fora da thread da janela).
pub fn gravar(copias: Vec<Copia>) -> Gravadas {
    let Some(b) = base() else { return Gravadas::default() };
    let pasta = match minha_pasta(&b) {
        Ok(p) => p,
        Err(e) => return Gravadas { certas: Vec::new(), erro: Some(e) },
    };
    let r = gravar_em(&pasta, copias);
    // Fechou enquanto esta gravação corria: o que ela deixou não pode voltar na próxima abertura.
    if FECHANDO.load(Ordering::Relaxed) {
        let _ = std::fs::remove_dir_all(&pasta);
        apagar_tudo();
    }
    r
}

/// Um desenho que falha não deixa os outros sem cópia, e a cópia anterior dele fica.
fn gravar_em(pasta: &Path, copias: Vec<Copia>) -> Gravadas {
    let mut r = Gravadas::default();
    for c in copias {
        // Nome de arquivo tem teto de 255 bytes, e o "Sem título" vem da tradução: sem o que os sistemas recusam.
        let mut titulo: String = c.nome.chars().map(|ch| if ch.is_control() || r#"/\:*?"<>|"#.contains(ch) { '_' } else { ch }).collect();
        while titulo.len() > 180 {
            titulo.pop();
        }
        let nome = format!("{}-{titulo}.fcdz", c.id);
        let feito = feathercad_io::gravar(&c.doc, feathercad_io::Formato::Fcdz).and_then(|g| {
            let parcial = pasta.join(format!(".{nome}.parcial"));
            let w = File::create(&parcial)
                .and_then(|mut f| {
                    std::io::Write::write_all(&mut f, &g.bytes)?;
                    f.sync_all()
                })
                .and_then(|()| std::fs::rename(&parcial, pasta.join(&nome)));
            match w {
                // O desenho pode ter mudado de nome durante a gravação anterior: só a cópia de agora vale.
                Ok(()) => apagar_em(pasta, c.id, Some(&nome)),
                Err(_) => drop(std::fs::remove_file(&parcial)),
            }
            w.map_err(|e| e.to_string())
        });
        match feito {
            Ok(()) => r.certas.push((c.id, c.versao)),
            Err(e) => r.erro = r.erro.or(Some(e)),
        }
    }
    r
}

/// Apaga a cópia de um desenho que foi salvo ou fechado.
pub fn apagar(id: u64) {
    if let Some((p, _)) = MINHA.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        apagar_em(p, id, None);
    }
}

fn apagar_em(pasta: &Path, id: u64, menos: Option<&str>) {
    let prefixo = format!("{id}-");
    for e in std::fs::read_dir(pasta).into_iter().flatten().flatten() {
        let nome = e.file_name().to_string_lossy().into_owned();
        if nome.starts_with(&prefixo) && Some(nome.as_str()) != menos {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// O app abriu os desenhos recolhidos e continua de pé.
pub fn abriu_bem() {
    for (p, _) in RECOLHIDAS.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        let _ = std::fs::remove_file(p.join(ABRINDO));
    }
}

/// Os desenhos recuperados já têm cópia nova, ou foram salvos ou fechados: as pastas da queda saem.
pub fn apagar_recolhidas() {
    for (p, trava) in std::mem::take(&mut *RECOLHIDAS.lock().unwrap_or_else(|e| e.into_inner())) {
        drop(trava); // no Windows o arquivo aberto não se apaga
        let _ = std::fs::remove_dir_all(p);
    }
}

/// Fechar o app de propósito (tudo salvo ou descartado): nada a recuperar.
pub fn apagar_tudo() {
    FECHANDO.store(true, Ordering::Relaxed);
    if let Some((p, trava)) = MINHA.lock().unwrap_or_else(|e| e.into_inner()).take() {
        drop(trava);
        let _ = std::fs::remove_dir_all(p);
    }
    apagar_recolhidas();
}

/// O que voltou das execuções que caíram.
#[derive(Default)]
pub struct Recolhido {
    /// `(nome do desenho, a cópia)`.
    pub desenhos: Vec<(String, PathBuf)>,
    /// As pastas que derrubaram o app da última vez: ficam no disco, sem abrir.
    pub puladas: Vec<PathBuf>,
    lidas: Vec<(PathBuf, File)>,
}

pub fn recolher() -> Recolhido {
    let Some(b) = base() else { return Recolhido::default() };
    let mut r = recolher_de(&b);
    RECOLHIDAS.lock().unwrap_or_else(|e| e.into_inner()).append(&mut r.lidas);
    r
}

/// A cópia que não abriu sai da pasta que vai ser apagada (uma versão nova do app, ou alguém, ainda pode salvá-la).
/// Devolve onde ela ficou.
pub fn guardar_estragada(copia: &Path) -> std::io::Result<PathBuf> {
    let nome = |p: Option<&Path>| p.and_then(Path::file_name).unwrap_or_default().to_string_lossy().into_owned();
    let execucao = copia.parent();
    let pasta = execucao.and_then(Path::parent).unwrap_or(Path::new("")).join("nao-abriram");
    std::fs::create_dir_all(&pasta)?;
    let destino = pasta.join(format!("{}-{}", nome(execucao), nome(Some(copia))));
    std::fs::rename(copia, &destino)?;
    Ok(destino)
}

fn recolher_de(base: &Path) -> Recolhido {
    let ordenados = |p: &Path| {
        let mut v: Vec<PathBuf> = std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect();
        v.sort();
        v
    };
    let mut r = Recolhido::default();
    for pasta in ordenados(base) {
        // Sem criar a trava: a pasta que ainda não tem uma é de uma janela que está nascendo agora.
        let Ok(trava) = std::fs::OpenOptions::new().write(true).open(pasta.join(TRAVA)) else { continue };
        if trava.try_lock().is_err() {
            continue; // outra janela do app está viva
        }
        if pasta.join(ABRINDO).exists() {
            r.puladas.push(pasta);
            continue;
        }
        let _ = File::create(pasta.join(ABRINDO));
        for caminho in ordenados(&pasta) {
            let nome = caminho.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let Some((_, titulo)) = nome.strip_suffix(".fcdz").and_then(|n| n.split_once('-')) else { continue };
            r.desenhos.push((titulo.to_string(), caminho));
        }
        r.lidas.push((pasta, trava));
    }
    r
}

#[cfg(test)]
mod testes {
    use super::*;
    use feathercad_core::geom::Ponto;

    fn copia(id: u64, linhas: usize) -> Copia {
        let mut doc = Documento::default();
        for i in 0..linhas {
            doc.adicionar_linha(Ponto::novo(0.0, i as f64), Ponto::novo(1.0, i as f64));
        }
        Copia { id, versao: linhas as u64, nome: "casa/1.dxf".into(), doc }
    }

    fn pasta_limpa(nome: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("feathercad-recuperacao-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        p
    }

    #[test]
    fn so_volta_o_da_execucao_que_caiu_e_uma_vez_so() {
        let base = pasta_limpa("queda");
        let (viva, trava_viva) = criar_pasta(&base).unwrap();
        let (caiu, trava_caiu) = criar_pasta(&base).unwrap();
        assert_eq!(gravar_em(&viva, vec![copia(7, 1)]).certas, [(7, 1)]);
        assert_eq!(gravar_em(&caiu, vec![copia(3, 2), copia(33, 1)]).certas, [(3, 2), (33, 1)]);
        apagar_em(&caiu, 33, None); // salvo antes da queda; o 3 não vai junto
        std::fs::write(caiu.join(".4-x.fcdz.parcial"), b"meio gravado").unwrap();
        drop(trava_caiu);
        let Recolhido { desenhos: docs, lidas, .. } = recolher_de(&base);
        assert_eq!(docs.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["casa_1.dxf"], "nem o da janela viva, nem o salvo, nem o parcial");
        assert_eq!(feathercad_io::abrir(&std::fs::read(&docs[0].1).unwrap()).unwrap().doc.entidades().len(), 2);
        assert!(recolher_de(&base).desenhos.is_empty(), "presa por quem recolheu, outra janela não traz de novo");
        drop(lidas);
        let r = recolher_de(&base);
        assert_eq!((r.desenhos.len(), r.puladas.len()), (0, 1), "caiu ao abrir: não tenta de novo, e a cópia fica");
        std::fs::remove_file(caiu.join(ABRINDO)).unwrap();
        assert_eq!(recolher_de(&base).desenhos.len(), 1, "nova queda depois de aberto, antes da cópia nova: ainda está lá");
        drop(trava_viva);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn gravacao_que_falha_avisa_e_deixa_a_copia_anterior_e_as_outras() {
        let base = pasta_limpa("falha");
        let (pasta, _trava) = criar_pasta(&base).unwrap();
        assert!(gravar_em(&pasta, vec![copia(1, 1)]).erro.is_none());
        // Uma pasta no lugar do arquivo parcial: gravar o 1 falha (vale também rodando como root).
        std::fs::create_dir(pasta.join(".1-casa_1.dxf.fcdz.parcial")).unwrap();
        let r = gravar_em(&pasta, vec![copia(1, 5), copia(2, 1)]);
        assert!(r.erro.is_some());
        assert_eq!(r.certas, [(2, 1)]);
        let antes = std::fs::read(pasta.join("1-casa_1.dxf.fcdz")).unwrap();
        assert_eq!(feathercad_io::abrir(&antes).unwrap().doc.entidades().len(), 1, "a cópia de antes fica");
        // Mudou de nome: a cópia com o nome velho sai.
        gravar_em(&pasta, vec![Copia { nome: "novo".into(), ..copia(2, 1) }]);
        assert!(pasta.join("2-novo.fcdz").exists() && !pasta.join("2-casa_1.dxf.fcdz").exists());
        let _ = std::fs::remove_dir_all(&base);
    }
}
