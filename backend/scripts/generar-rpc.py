import re,glob,sys
ESCRITURA={'git_commit','git_cambiar_rama','git_crear_rama','git_renombrar_rama','git_merge','git_eliminar_rama','git_eliminar_rama_remota','git_fetch','git_pull','git_push','git_publicar','git_stash_guardar','git_stash_recuperar','git_stash_renombrar','git_stash_eliminar','git_descartar','clon_ejecutar'}
EXCLUIR={'proveedor_probar'}
LISTA={'repos_detectar','repos_agregar','repos_quitar','clon_ejecutar'}
SERV={'RegistroRepos':'State(&*s.repos)','RegistroWorkspaces':'State(&s.workspaces)','AlmacenConfigWorkspace':'State(s.configs)','Tokens':'State(&s.tokens)','DestinosClon':'State(crate::sidecar::destinos())'}
registros=[]
for p in sorted(glob.glob('src/commands/*.rs')):
    if p.endswith('mod.rs'): continue
    s=open(p).read()
    s=re.sub(r"\n// --- rpc generado ---.*","",s,flags=re.S)
    modulo=p.split('/')[-1][:-3]
    gen=[]
    for m in re.finditer(r"pub (async )?fn (\w+)\(([^)]*)\)\s*->\s*([^{]+)\{",s):
        asin,nombre,args,ret=m.groups()
        if nombre in EXCLUIR: continue
        params=[]; llamada=[]; tokens=False
        for a in [x.strip() for x in re.split(r",\s*\n|,\s*(?=\w+:)",args) if x.strip()]:
            n,t=a.split(':',1); n=n.strip(); t=t.strip().rstrip(',')
            ms=re.match(r"State<'_,\s*(\w+)>",t)
            if ms:
                llamada.append(SERV[ms.group(1)]); tokens|= ms.group(1)=='Tokens'
            elif t=='WebviewWindow': llamada.append('crate::tauri::WebviewWindow { emisor: ctx.emisor() }')
            elif t=='AppHandle': llamada.append('crate::tauri::AppHandle')
            elif 'Arc<RegistroRepos>' in t: llamada.append('s.repos.clone()')
            else:
                params.append((n,t)); llamada.append('p.'+n)
        struct='P'+''.join(x.capitalize() for x in nombre.split('_'))
        campos=''.join(f"        {n}: {t},\n" for n,t in params)
        remoto = modulo in ('pipelines','pull_requests') and nombre not in ('pr_ramas','pr_revisar')
        if remoto:
            llamada = ['State(&config)' if x=='State(s.configs)' else x for x in llamada]
        servicios = (f"let (s, config) = crate::ajustes::remoto(ctx, &p.repo, {str(tokens).lower()})?;" if remoto else
            f"let s = Servicios::de(ctx, {str(nombre in ESCRITURA).lower()}, {str(tokens).lower()}, {str(nombre in LISTA).lower()})?;")
        call=f"super::{nombre}({', '.join(llamada)})"
        cuerpo=f"s.bloquear({call})" if asin else call
        gen.append(f'''
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct {struct} {{
{campos}    }}

    pub fn {nombre}(ctx: &Contexto, p: {struct}) -> Result<Value, Error> {{
        {servicios}
        responder({cuerpo})
    }}
''')
        registros.append((nombre,f"commands::{modulo}::rpc::{nombre}"))
    if gen:
        s=s.rstrip()+"\n\n// --- rpc generado ---\n// Lo genera scripts/generar-rpc.py: un método del sidecar por comando, con sus parámetros.\n#[allow(unused_variables, clippy::redundant_locals)]\npub mod rpc {\n    use super::*;\n    use crate::sidecar::{Servicios, responder};\n    use argos_sidecar::{Contexto, Error};\n    use serde::Deserialize;\n    use serde_json::Value;\n"+''.join(gen)+"}\n"
        if modulo=='pipelines':
            s=s.replace('use crate::sidecar::{Servicios, responder};','use crate::sidecar::responder;')
        open(p,'w').write(s)
with open('src/metodos.rs','w') as f:
    f.write("// Lo genera scripts/generar-rpc.py. Registra cada comando como método del sidecar.\nuse crate::commands;\nuse argos_sidecar::Modulo;\n\npub fn registrar(m: Modulo) -> Modulo {\n    m")
    for n,r in registros: f.write(f"\n        .metodo(\"{n}\", {r})")
    f.write("\n}\n")
print(len(registros),'métodos')
