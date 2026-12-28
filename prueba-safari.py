"""Usa la interfaz publicada en Safari, paso a paso."""
import os, re, subprocess, sys, time, urllib.request, urllib.error
from selenium import webdriver
from selenium.webdriver.common.by import By
from selenium.webdriver.common.keys import Keys
from selenium.webdriver.support.ui import WebDriverWait

def pdf(lines):
    text = "BT /F1 15 Tf 72 740 Td 26 TL " + " ".join(f"({l}) Tj T*" for l in lines) + " ET"
    objects = ["<< /Type /Catalog /Pages 2 0 R >>", "<< /Type /Pages /Kids [4 0 R] /Count 1 >>",
               "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
               "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 5 0 R /Resources << /Font << /F1 3 0 R >> >> >>",
               f"<< /Length {len(text)} >>\nstream\n{text}\nendstream"]
    out, offsets = "%PDF-1.4\n", []
    for n, o in enumerate(objects, 1):
        offsets.append(len(out)); out += f"{n} 0 obj\n{o}\nendobj\n"
    xref = len(out)
    out += f"xref\n0 {len(objects)+1}\n0000000000 65535 f \n" + "".join(f"{o:010} 00000 n \n" for o in offsets)
    return out + f"trailer << /Size {len(objects)+1} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF"

def thesis(name, title, author, year):
    open(name, "w", encoding="latin-1").write(pdf(["UNIVERSIDAD NACIONAL MAYOR DE SAN MARCOS", "Facultad de Ingeniería de Sistemas", title, "TESIS", "Para optar el Título Profesional de Ingeniero de Sistemas", "AUTOR", author, "Lima, Perú", year]))

thesis("agua.pdf", "Calidad del agua en la cuenca del río Rímac", "José Quispe Mamani", "2021")
thesis("redes.pdf", "Sistema web para el control de inventarios", "Ana Paz", "2020")
home = os.path.join(os.getcwd(), "casa"); os.makedirs(home, exist_ok=True)
env = {**os.environ, "HOME": home}
print(subprocess.run(["kento", "add", "agua.pdf", "redes.pdf"], env=env, capture_output=True, text=True).stdout)

def start(path):
    app = subprocess.Popen(["kento", "ui"], env={**env, "PATH": path}, stdout=subprocess.PIPE, text=True)
    for line in app.stdout:
        if line.startswith("http"): return app, line.strip()
kento = subprocess.run(["which", "kento"], capture_output=True, text=True).stdout.strip()
os.symlink(kento, "kento-aqui")

# Con el PATH normal lo abre el navegador del sistema: entonces la clave ya está gastada.
app, url = start(os.environ["PATH"]); time.sleep(12)
try: used = urllib.request.urlopen(url).status
except urllib.error.HTTPError as error: used = error.code
print("lo abre solo:", "sí" if used == 403 else f"no ({used})"); app.send_signal(2); app.wait()

# Sin `open` a mano, la clave queda para la prueba.
only = os.path.join(os.getcwd(), "solo"); os.makedirs(only, exist_ok=True); os.symlink(kento, only + "/kento")
app, url = start(only + ":/opt/homebrew/bin")
d = webdriver.Safari(); print("Safari", d.capabilities["browserVersion"]); d.set_window_size(1440, 900)
wait = lambda what: WebDriverWait(d, 15).until(lambda _: d.execute_script("return " + what))
click = lambda text: next(b for b in d.find_elements(By.CSS_SELECTOR, "button, a, label") if b.text.strip() == text and b.is_displayed()).click()
step = ""
try:
    step = "entrar"; d.get(url); wait("document.querySelectorAll('.works a').length === 2"); assert "clave" not in d.current_url
    print("fondo:", d.execute_script("return getComputedStyle(document.body).backgroundColor"), "· letra:", d.execute_script("return getComputedStyle(document.body).color"))
    step = "abrir una obra"; d.find_element(By.PARTIAL_LINK_TEXT, "Calidad del agua").click(); wait("document.querySelector('.work h1')"); time.sleep(4); d.save_screenshot("1-obra.png")
    step = "separar el apellido"; click("Quispe Mamani"); wait("document.querySelector('.who').textContent.includes('Quispe Mamani')")
    step = "corregir la fecha"; d.find_element(By.ID, "edit-date").click(); e = d.find_element(By.ID, "editor"); e.clear(); e.send_keys("30/05/2021", Keys.ENTER); wait("document.body.textContent.includes('2021-05-30')")
    step = "confirmar"; click("Confirmar"); wait("document.querySelector('.eyebrow').textContent.includes('Confirmada')")
    step = "citar"; click("Citar"); wait("document.getElementById('ask').open"); assert "quispe2021calidad" in d.find_element(By.CSS_SELECTOR, "dialog pre").text; d.save_screenshot("2-citar.png"); click("Cerrar"); wait("!document.getElementById('ask').open")
    step = "buscar"; d.find_element(By.ID, "search").send_keys("inventarios"); wait("document.querySelectorAll('.works a').length === 1 && document.querySelectorAll('.works mark').length > 0"); d.save_screenshot("3-buscar.png")
    step = "Drive"; click("Google Drive"); wait("!document.getElementById('drive').hidden && document.querySelector('#drive h1')"); d.save_screenshot("4-drive.png")
    step = "recargar"; d.refresh(); wait("document.querySelector('#drive h1')"); print("RECORRIDO COMPLETO")
except Exception as error:
    d.save_screenshot("fallo.png"); print(f"FALLA en «{step}»: {type(error).__name__} {str(error)[:300]}"); sys.exit(1)
finally:
    d.quit(); app.send_signal(2); print("cierra con", app.wait())
