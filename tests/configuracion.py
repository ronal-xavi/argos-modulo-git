"""Prueba del protocolo con dos repos locales, un almacén simulado y sin red."""
import json
from pathlib import Path
from subprocess import Popen, PIPE, run
from tempfile import TemporaryDirectory

with TemporaryDirectory() as carpeta:
    base = Path(carpeta).resolve()
    repos = [base/'azure', base/'github']
    for repo, url in zip(repos, ['https://dev.azure.com/org/proyecto/_git/api', 'git@github.com:equipo/api.git']):
        run(['git','init','-q',repo],check=True)
        run(['git','-C',repo,'remote','add','origin',url],check=True)
    (base/'repos.json').write_text(json.dumps(list(map(str,repos))))
    permisos = ['workspace.read','network','secrets','process.spawn']
    ws = dict(id='w',nombre='integracion',ruta=str(base))
    secretos = {}
    lecturas = []
    def enviar(**msg):
        proc.stdin.write(json.dumps(dict(jsonrpc='2.0',**msg))+'\n')
        proc.stdin.flush()
    def llamar(metodo,params, error=None):
        if metodo != 'argos/iniciar':
            params=dict(contexto=dict(ws=ws,permisos=permisos),params=params)
        enviar(id=42,method=metodo,params=params)
        while True:
            r=json.loads(proc.stdout.readline())
            if 'method' not in r: break
            servicio=r['method']
            clave=r['params']['clave']
            resultado=None
            if servicio=='argos/secreto.guardar': secretos[clave]=r['params']['valor']
            elif servicio=='argos/secreto.borrar': secretos.pop(clave,None)
            else:
                assert servicio=='argos/secreto.leer'
                lecturas.append(clave)
                resultado=dict(valor=secretos.get(clave))
            enviar(id=r['id'],result=resultado)
        assert 'valor-simulado' not in str(r)
        if error:
            assert r.get('error',{}).get('data',{}).get('codigo')==error,r
        else:
            assert 'result' in r,r
            return r['result']
    for paso in range(2):
        with Popen(['backend/target/release/argos-repos'],stdin=PIPE,stdout=PIPE,text=True) as proc:
            try:
                llamar('argos/iniciar',dict(protocolo=1,core='0.3.3',modulo=dict(id='argos.repos',version='2.0.7'),datos=str(base)))
                ids={x['nombre']:x['id'] for x in llamar('repos_listar',dict(workspace='w'))}
                a=ids['azure']
                d=llamar('git_config_leer',dict(repo=a))
                assert d['proveedor']=='azure' and d['origen']['proyecto']=='proyecto'
                c=d['config']
                if paso:
                    assert c['ramasProtegidas']=='^main$' and c['automatico']
                    assert c['proveedor']=='azure' and c['organizacion']=='org'
                    llamar('clon_proyectos',dict(workspace='w'),'sin_token')
                    assert lecturas[-1]=='azure:org'
                    break
                c['ramasProtegidas']='^main$'
                p=dict(workspace='w',repo=a,config=c,destino='azure:org',token='valor-simulado')
                llamar('git_config_guardar',dict(p,destino='github:equipo'),'config_git')
                assert not secretos
                manual=dict(p,repo=None,config=dict(c,automatico=False,proveedor='azure',organizacion='org'))
                llamar('git_config_guardar',manual)
                assert secretos=={'azure:org':'valor-simulado'}
                llamar('git_config_borrar_token',dict(manual,token=None))
                assert not secretos
                llamar('git_config_guardar',p)
                guardada=llamar('git_config_leer',dict(repo=a))['config']
                assert guardada['proveedor']=='azure' and guardada['organizacion']=='org'
                assert secretos=={'azure:org':'valor-simulado'}
                assert b'valor-simulado' not in (base/'config_workspace.sqlite').read_bytes()
                llamar('git_config_borrar_token',dict(p,token=None))
                assert not secretos
                llamar('pipelines_listar',dict(repo=a,filtros={}),'sin_token')
                llamar('pr_listar',dict(repo=ids['github']),'sin_token')
                assert lecturas==['azure:org','github:equipo'],lecturas
                llamar('clon_proyectos',dict(workspace='w'),'sin_token')
                llamar('clon_repos',dict(workspace='w',proyecto='proyecto'),'sin_token')
                llamar('pr_listar',dict(repo=a),'sin_token')
                assert lecturas[-3:]==['azure:org']*3, lecturas
                llamar('git_config_guardar',dict(p,token=None))
                permisos.remove('secrets')
                llamar('git_config_guardar',p,'permiso_denegado')
                permisos.append('secrets')
            finally:
                proc.stdin.close()
                proc.wait(timeout=5)
print('OK · Azure, GitHub, permisos, almacén simulado y persistencia')
