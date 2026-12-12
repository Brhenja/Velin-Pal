#!/usr/bin/env python3
"""Genera el corpus de entrenamiento de Velin Pal (herramienta de desarrollo).

Uso: python3 tools/corpus.py > corpus.txt
Cada línea es «intencion|frase». Es determinista (semilla fija).
"""
import random
import sys

R = random.Random(20261212)

APPS = ["paint", "calculadora", "bloc de notas", "navegador", "thorium", "firefox", "chrome",
        "word", "excel", "powerpoint", "spotify", "vlc", "discord", "steam", "minecraft",
        "launcher", "powershell", "terminal", "administrador de tareas", "panel de control",
        "explorador de archivos", "geometry dash", "obs", "notepad", "7zip", "winrar",
        "administrador de dispositivos", "velin launcher", "editor de texto", "reproductor",
        "gimp", "audacity", "blender", "telegram", "whatsapp", "zoom", "edge", "brave",
        "visual studio code", "git bash", "cmd", "configuracion", "el juego", "internet"]
CARPETAS = ["escritorio", "descargas", "documentos", "imagenes", "musica", "videos",
            "carpeta personal", "mi carpeta", "carpeta de usuario", "la carpeta de descargas",
            "el escritorio", "mis documentos", "las descargas", "mis fotos", "mis descargas"]
CARPETAS_ORD = ["escritorio", "descargas", "documentos", "imagenes", "musica", "videos",
                "carpeta personal", "mi carpeta", "el escritorio", "las descargas",
                "mis documentos", "mis fotos", "mis descargas", "la carpeta de descargas"]
TIPOS = ["pdf", "zip", "txt", "foto", "imagen", "video", "cancion", "documento", "planilla",
         "excel", "presentacion", "archivo", "carpeta", "word", "mp3", "jpg", "png", "rar",
         "iso", "exe", "apunte", "texto"]
COSAS = ["historia", "mods", "contraseñas", "tarea", "factura", "perro", "vacaciones", "cv",
         "curriculum", "apuntes", "1.12.2", "velin", "juego", "matematica", "recibo", "fotos del viaje",
         "informe", "presupuesto", "contrato", "receta", "musica", "cumpleaños", "trabajo practico",
         "lista de compras", "mods de minecraft", "geografia", "ingles", "resumen", "tesis",
         "manual", "planos", "cuentas", "fiesta", "lengua", "fisica", "quimica", "biologia"]

def pick(xs):
    return R.choice(xs)

def num():
    t = R.random()
    if t < 0.6:
        return str(R.randint(1, 20))
    if t < 0.9:
        return str(R.randint(21, 999))
    return str(R.randint(1000, 99999))

# ------------------------------------------------------------------ plantillas
def abrir():
    v = pick(["abri", "abre", "abrime", "abrir", "abrí", "abrime el", "lanza", "lanzá", "ejecuta",
              "ejecutá", "arranca", "arrancá", "inicia", "iniciá", "prende", "prendé", "pone",
              "poneme", "mostrame", "llevame a", "anda a", "andá a", "entra a", "entrá a",
              "quiero abrir", "necesito abrir", "quiero usar", "quiero ver", "podes abrir",
              "podrias abrir", "me abris", "me abrís", "dale abri", "abrime por favor",
              "necesito el", "quiero entrar a", "tenes que abrir", "puedes abrir", "abre el",
              "abri el", "abrí la", "abrime la", "quiero jugar a", "arrancame", "abrime que lo necesito"])
    if R.random() < 0.6:
        o = pick(APPS)
        a = pick(["", "", "el ", "la ", "mi "])
        s = f"{v} {a}{o}"
    else:
        o = pick(CARPETAS)
        s = f"{v} {o}"
        if R.random() < 0.3:
            s = pick(["abri", "mostrame", "abrime"]) + " la carpeta de " + pick(["descargas", "documentos", "imagenes", "musica", "videos"])
    return s

def buscar():
    t = R.random()
    tipo = pick(TIPOS)
    cosa = pick(COSAS)
    if t < 0.25:
        v = pick(["busca", "buscá", "buscame", "encontra", "encontrá", "encontrame", "ubica", "ubicá",
                  "fijate si esta", "fijate donde esta", "rastrea", "necesito encontrar", "quiero encontrar",
                  "ayudame a encontrar", "tenes que buscar", "podes buscar", "me buscas", "buscame por favor"])
        return f"{v} el {tipo} de {cosa}"
    if t < 0.45:
        v = pick(["donde esta", "dónde está", "donde quedo", "donde dejé", "donde guarde", "donde habre dejado",
                  "donde se metio", "en donde esta", "a donde fue", "donde andara", "donde puse"])
        return f"{v} el {tipo} de {cosa}"
    if t < 0.65:
        v = pick(["no encuentro", "no encuentro mas", "perdi", "se me perdio", "se me perdió", "no me acuerdo donde deje",
                  "no se donde esta", "no se donde deje", "no veo", "no puedo encontrar", "no doy con",
                  "extravié", "se perdio", "me falta"])
        return f"{v} el {tipo} de {cosa}"
    if t < 0.8:
        v = pick(["busca", "buscá", "encontrame", "buscame"])
        w = pick(["que dice", "que se llama", "llamado", "con nombre", "que contiene", "que diga"])
        return f"{v} el {tipo} {w} {cosa}"
    if t < 0.9:
        return f"{pick(['busca', 'buscá', 'buscame', 'encontrame'])} {cosa}"
    v = pick(["busca", "buscá", "buscame"])
    return f"{v} {pick(['todos los', 'los', 'mis', 'unos'])} {tipo}s de {cosa}"

def ordenar():
    t = R.random()
    c = pick(CARPETAS_ORD)
    if t < 0.55:
        v = pick(["ordena", "ordená", "ordename", "ordenar", "acomoda", "acomodá", "acomodame", "organiza",
                  "organizá", "organizame", "pone en orden", "poné en orden", "arregla", "arreglame",
                  "clasifica", "clasificá", "limpia", "limpiá", "ordena un poco", "acomodame un poco",
                  "quiero ordenar", "necesito ordenar", "podes ordenar", "podrias ordenar", "dale ordena",
                  "hace orden en", "hacé orden en", "tenes que ordenar", "me ordenas"])
        s = f"{v} {c}"
        if R.random() < 0.25:
            s += " " + pick(["pero guarda como esta ahora por las dudas", "con vista previa", "y mostrame antes que haces",
                             "pero preguntame primero", "asi despues lo puedo deshacer", "porfa"])
        return s
    if t < 0.85:
        f = pick(["{c} es un desastre", "{c} esta hecho un desastre", "{c} esta lleno de cosas", "{c} esta re desordenado",
                  "tengo un quilombo en {c}", "no se puede ver nada en {c}", "{c} esta muy desordenado",
                  "mi {c} es un caos", "{c} esta imposible", "hay mucho lio en {c}", "esta todo mezclado en {c}"])
        return f.format(c=c)
    return pick(["tengo todo desordenado", "esta todo tirado", "mi compu es un desastre", "quiero tener todo mas prolijo",
                 "ordename los archivos", "ordena todo", "ordenar archivos", "agrupa mis archivos por tipo"])

def deshacer():
    base = pick(["deshace", "deshacé", "deshaz", "desacer", "desace", "volve atras", "volvé atrás", "volver atras",
                 "volve a como estaba", "volvé a como estaba", "revertí", "revierte", "revertir", "restaura",
                 "restaurá", "devolve todo", "devolvé todo", "devolveme todo como estaba", "dejalo como antes",
                 "deja todo como estaba", "cancela lo que hiciste", "anula lo ultimo", "anulá lo último",
                 "me arrepenti", "me arrepentí", "no me gusto como quedo", "no me gustó cómo quedó", "ctrl z",
                 "volve todo como antes", "quiero volver atras", "quiero deshacer", "necesito deshacer",
                 "podes deshacer eso", "pone todo como estaba", "poné todo como estaba", "hacé como si nada",
                 "deshaceme eso", "deshacelo", "revertilo", "undo"])
    if R.random() < 0.3:
        base += " " + pick(["lo del escritorio", "lo de descargas", "la ordenada", "el orden", "lo de documentos",
                             "la ordenada del escritorio", "el ordenamiento"])
    return base

def saludo():
    s = pick(["hola", "holis", "holu", "holaaa", "buenas", "buen dia", "buenos dias", "buenas tardes", "buenas noches",
              "ey", "eyy", "che", "que tal", "hello", "hi", "wenas", "buendia", "hola que tal", "hola como va",
              "ola", "hey", "buenas buenas", "alo", "saludos", "hola hola", "buen dia como va", "hola de nuevo",
              "hola otra vez", "ahi estoy", "ya volvi", "volvi", "aca estoy", "hola pal", "hola velin"])
    return s

def estado():
    return pick(["como andas", "como estas", "como estás", "que haces", "qué hacés", "todo bien", "como va", "como te va",
                 "como te va la vida", "que contas", "qué contás", "como te sentis", "como te sentís", "estas bien",
                 "estás bien", "que onda", "que tal andas", "como andamos", "como va todo", "todo tranqui", "todo en orden",
                 "y vos como estas", "y vos que tal", "como te encuentras", "que me contas", "que novedades tenes",
                 "como pasaste el dia", "como llevas el dia", "como te trata la vida", "todo ok por ahi",
                 "como estas hoy", "como andas hoy", "como te fue hoy", "que se cuenta"])

def gracias():
    return pick(["gracias", "muchas gracias", "mil gracias", "genial", "joya", "barbaro", "bárbaro", "excelente",
                 "te agradezco", "sos un crack", "buenisimo", "perfecto", "gracias crack", "ok gracias", "dale gracias",
                 "gracias capo", "gracias genio", "gracias por la ayuda", "muy bien gracias", "listo gracias",
                 "que bueno", "me sirvio", "me sirvió gracias", "esta perfecto", "gracias loco", "ta bien gracias",
                 "estuvo bueno", "buenisimo gracias", "genio", "sos un genio", "grande", "gracias totales",
                 "mil gracias che", "me salvaste", "qué bien funciona", "funciono perfecto", "ahora si, gracias"])

def despedida():
    return pick(["chau", "chao", "adios", "adiós", "hasta luego", "nos vemos", "me voy", "hasta mañana", "hasta pronto",
                 "que descanses", "me voy a dormir", "cuidate", "un abrazo", "bye", "chauu", "chau chau", "nos vemos luego",
                 "hasta la proxima", "me tengo que ir", "ya me voy", "te dejo", "me retiro", "hasta mas tarde",
                 "bueno me voy", "nos vemos mañana", "chau nos vemos", "que tengas buen dia", "buenas noches me voy",
                 "chau velin", "adios velin", "hasta la vista", "me despido", "ya termine", "eso es todo por hoy"])

def identidad():
    return pick(["quien sos", "quién sos", "como te llamas", "cómo te llamás", "que sos", "qué sos", "quien te hizo",
                 "quién te creó", "de donde sos", "sos una ia", "sos humano", "sos un robot", "contame de vos",
                 "cual es tu nombre", "presentate", "como te dicen", "vos quien sos", "tenes nombre", "quien sos vos",
                 "que clase de programa sos", "sos una inteligencia artificial", "que es velin pal", "para quien trabajas",
                 "quien te programo", "con quien hablo", "en que estas hecho", "estas hecho en rust", "sos inteligente",
                 "cuanto pesas", "como funcionas", "como pensas", "como es que entendes"])

def capacidades():
    return pick(["ayuda", "ayudame", "help", "que podes hacer", "qué podés hacer", "que sabes hacer", "qué sabés hacer",
                 "para que servis", "para qué servís", "en que me podes ayudar", "que comandos hay", "como te uso",
                 "no se que pedirte", "que cosas haces", "que puedo pedirte", "que me ofreces", "mostrame que haces",
                 "que funciones tenes", "lista de comandos", "como se usa esto", "que se puede hacer aca",
                 "dame ayuda", "necesito ayuda", "en que andas", "tenes funciones", "cuales son tus funciones",
                 "que tareas haces", "decime que sabes hacer", "como te pido las cosas", "dame ejemplos"])

def chiste():
    return pick(["contame un chiste", "decime un chiste", "otro chiste", "haceme reir", "hacéme reír", "tira un chiste",
                 "tirá un chiste", "sabes algun chiste", "decime algo gracioso", "chiste", "contame algo divertido",
                 "reime", "haceme un chiste", "otro mas", "quiero un chiste", "otro chiste por favor",
                 "contame otro chiste", "dame un chiste", "decime algo divertido", "ponete gracioso", "hacete el gracioso",
                 "tenes algun chiste", "chistes", "me contas un chiste", "algo para reirme", "haceme reir un rato",
                 "contame algo gracioso", "otro chiste dale", "dale otro", "mas chistes", "chiste de programadores"])

def queja():
    return pick(["sos malo", "sos malisimo", "no servis", "no servís", "no entendes nada", "que inutil", "qué inútil",
                 "andas mal", "sos un desastre", "te equivocaste", "eso estuvo mal", "que burro", "no me sirve",
                 "no es lo que pedi", "que lento", "sos lento", "no funciona", "no entendiste", "que porqueria",
                 "estas roto", "sos horrible", "no hiciste lo que te pedi", "otra vez mal", "volviste a fallar",
                 "no me entendes", "sos tonto", "sos un inutil", "que mal que andas", "es una basura", "no andas",
                 "hiciste cualquiera", "eso no era", "no era eso", "te mandaste una", "pesimo", "malisimo"])

def internet():
    t = R.random()
    lug = pick(["buenos aires", "cordoba", "rosario", "mendoza", "mi ciudad", "hoy", "mañana", "el finde", "esta semana", ""])
    if t < 0.2:
        return pick(["decime el clima", "como esta el clima", "va a llover", "llovera mañana", "va a llover mañana",
                     "que temperatura hace", "hace frio afuera", "hay que llevar paraguas", "cual es el pronostico",
                     "cuanto calor hace", "esta lloviendo", "va a hacer calor"]) + " " + lug
    if t < 0.35:
        return pick(["cuales son las noticias", "que paso hoy en el mundo", "dame las noticias", "ultimas noticias",
                     "que esta pasando en el pais", "novedades del dia", "titulares de hoy", "que dicen las noticias"])
    if t < 0.5:
        return pick(["a cuanto esta el dolar", "cotizacion del dolar", "cuanto esta el dolar blue", "precio del bitcoin",
                     "cuanto sale un iphone", "cuanto cuesta una pc gamer", "como cotiza el euro", "valor del dolar hoy",
                     "cuanto esta la nafta", "precio de las acciones"])
    if t < 0.65:
        return pick(["pone una cancion", "poneme musica", "reproduci una playlist", "pone youtube", "pone un video de gatos",
                     "quiero escuchar a charly garcia", "reproduci spotify", "pone la radio", "que suene algo",
                     "pone musica para estudiar", "pone el partido", "quiero ver una serie", "pone netflix"])
    if t < 0.8:
        return pick(["manda un mensaje a mi mama", "mandale un whatsapp a juan", "llama a mi hermano", "envia un mail",
                     "escribile a pedro", "llama a una ambulancia", "mandame un correo", "avisale a mi jefe",
                     "responde ese mail", "contestale el mensaje", "llamame un taxi", "pedime una pizza"])
    if t < 0.9:
        return pick(["pone una alarma", "recordame algo mañana", "agenda una reunion", "pone un recordatorio",
                     "despertame a las 7", "anotame una cita", "avisame en 10 minutos", "programa un temporizador",
                     "cuando es el proximo feriado", "que dia es el feriado", "cuanto falta para navidad"])
    return pick(["busca en google", "buscá en internet", "traduci esto al ingles", "dame una receta de milanesas",
                 "quien gano el partido", "resultado del partido", "como llego al centro",
                 "como esta el transito", "busca en youtube", "quien es el presidente", "como se dice hola en ingles",
                 "quien va ganando el campeonato", "que paso hoy con el dolar", "a que hora juega river"])

def hora():
    return pick(["que hora es", "qué hora es", "me decis la hora", "la hora", "que horas son", "tenes hora",
                 "hora", "que hora tenes", "decime la hora", "me das la hora", "sabes que hora es", "hora actual",
                 "a que hora estamos", "que hora es ahora", "horario", "que hora es ya", "me pasas la hora",
                 "decime que hora es", "hora porfa", "que hora marca el reloj", "tenes la hora", "q hora es", "ke hora es"])

def fecha():
    return pick(["que dia es hoy", "qué día es hoy", "a cuanto estamos", "que fecha es", "en que dia estamos",
                 "que dia de la semana es", "estamos a cuanto", "fecha de hoy", "fecha", "que fecha tenemos hoy",
                 "decime la fecha", "me decis que dia es", "que dia es", "a que fecha estamos", "que mes es",
                 "en que mes estamos", "que dia es mañana", "hoy es lunes", "cuando es hoy", "dia de hoy",
                 "sabes que dia es", "q dia es hoy", "la fecha de hoy", "fecha actual", "dia y fecha"])

def calculo():
    a, b = num(), num()
    pre = pick(["cuanto es", "cuanto da", "cuanto sale", "calcula", "calculame", "cuanto s", "cuanto son", "cual es",
                "resolve", "decime cuanto es", "me decis cuanto es", "dime cuanto es", "", "", ""])
    t = R.random()
    if t < 0.35:
        op = pick(["mas", "menos", "por", "x", "dividido", "dividido por", "sobre", "entre", "+", "-", "*", "/"])
        return f"{pre} {a} {op} {b}".strip()
    if t < 0.5:
        return f"{pre} {pick(['la raiz cuadrada de', 'raiz cuadrada de', 'la raiz de', 'raiz de'])} {R.choice([4, 9, 16, 25, 36, 49, 64, 81, 100, 144, 169, 225, 400, 10, 2])}".strip()
    if t < 0.62:
        return f"{pre} {a} {pick(['al cuadrado', 'al cubo', 'elevado a ' + str(R.randint(2, 6)), 'a la ' + str(R.randint(2, 5))])}".strip()
    if t < 0.75:
        return f"{pre} {pick(['el', ''])} {R.choice([5, 10, 15, 20, 25, 30, 50, 75])} {pick(['%', 'por ciento', '% de'])} de {num()}".replace("% de de", "% de").strip()
    if t < 0.85:
        return f"{pick(['suma', 'sumame', 'sumá'])} {a} y {b}"
    if t < 0.92:
        return f"{pick(['multiplica', 'multiplicá'])} {a} por {b}"
    return f"{pre} ({a} + {b}) * {R.randint(2, 9)}".strip()


CONCEPTOS = ["la fotosintesis", "una red neuronal", "la gravedad", "el sistema solar", "la democracia", "un agujero negro",
             "la inflacion", "el adn", "una celula", "la revolucion industrial", "el cambio climatico", "internet",
             "un virus", "la electricidad", "el big bang", "la evolucion", "un volcan", "la energia solar", "el petroleo",
             "la relatividad", "un algoritmo", "la inteligencia artificial", "el renacimiento", "la tectonica de placas",
             "un eclipse", "la mitosis", "el efecto invernadero", "la teoria de cuerdas", "la fisica cuantica", "un huracan",
             "la economia", "el capitalismo", "el feudalismo", "la filosofia", "el tango", "el futbol", "el ajedrez",
             "la musica", "el cine", "la pintura", "un atomo", "una molecula", "el ciclo del agua", "la vitamina c",
             "la diabetes", "la lengua castellana", "el sistema nervioso", "la sangre", "los dinosaurios", "los andes",
             "el amazonas", "la antartida", "el oceano pacifico", "la luna", "marte", "jupiter", "la via lactea", "linux",
             "windows", "el lenguaje rust", "python", "un transistor", "la fibra optica", "el mate", "el asado", "el dulce de leche",
             "la guerra fria", "la segunda guerra mundial", "el imperio romano", "los incas", "los mayas", "la revolucion francesa",
             "el holocausto", "la independencia argentina", "el cruce de los andes", "las pirámides de egipto", "el coliseo",
             "un terremoto", "un tsunami", "la lluvia acida", "el reciclaje", "la biodiversidad", "los hongos", "las abejas",
             "los tiburones", "las ballenas", "el cerebro humano", "el corazon", "los pulmones", "el sistema inmunologico"]
PERSONAS = ["san martin", "belgrano", "einstein", "newton", "darwin", "maradona", "messi", "borges", "cortazar", "gardel",
            "evita peron", "napoleon", "cleopatra", "leonardo da vinci", "picasso", "mozart", "beethoven", "galileo",
            "marie curie", "tesla", "alan turing", "ada lovelace", "gandhi", "mandela", "churchill", "sarmiento", "alfonsina storni",
            "frida kahlo", "che guevara", "simon bolivar", "colon", "magallanes", "hipatia", "aristoteles", "platon", "socrates",
            "cervantes", "shakespeare", "stephen hawking", "carl sagan", "juana azurduy", "mafalda", "quino", "charly garcia"]
PAISES = ["francia", "argentina", "espana", "italia", "alemania", "japon", "china", "brasil", "chile", "mexico", "peru",
          "uruguay", "paraguay", "bolivia", "colombia", "canada", "egipto", "grecia", "rusia", "india", "australia", "portugal",
          "inglaterra", "suiza", "noruega", "turquia", "cuba", "venezuela", "ecuador", "sudafrica"]
EVENTOS = ["1810", "la revolucion de mayo", "la guerra de malvinas", "1945", "la caida del muro de berlin", "el hundimiento del titanic",
           "la llegada a la luna", "el mundial del 78", "la crisis de 2001", "la primera guerra mundial", "la peste negra"]

def saber():
    t = R.random()
    c = pick(CONCEPTOS)
    p = pick(PERSONAS)
    pa = pick(PAISES)
    if t < 0.28:
        return pick(["que es", "que son", "que significa", "defini", "explicame que es", "decime que es", "me explicas que es",
                     "sabes que es", "me decis que es", "que quiere decir", "como se define", "de que se trata"]) + " " + c
    if t < 0.48:
        return pick(["quien fue", "quien es", "quienes fueron", "contame de", "contame sobre", "hablame de", "que sabes de",
                     "dame datos de", "informacion sobre", "cuando nacio", "donde nacio", "por que es famoso", "que hizo"]) + " " + p
    if t < 0.62:
        return pick(["cual es la capital de", "cuantos habitantes tiene", "donde queda", "que idioma se habla en",
                     "contame sobre", "que moneda usa", "cual es la bandera de", "que continente es"]) + " " + pa
    if t < 0.72:
        return pick(["que paso en", "contame sobre", "explicame", "cuando fue", "por que paso", "que causo"]) + " " + pick(EVENTOS)
    if t < 0.84:
        return pick(["como funciona", "para que sirve", "como se forma", "de que esta hecho", "como se produce", "por que existe",
                     "cual es la importancia de", "cuanto mide", "cuanto pesa"]) + " " + c
    if t < 0.92:
        return pick(["wikipedia", "wiki", "buscame en wikipedia", "busca en wikipedia", "mira en wikipedia"]) + " " + pick([c, p, pa])
    return pick(["sabes algo de", "sabes sobre", "me contas algo de", "decime algo sobre", "quiero saber de", "quiero aprender sobre",
                 "necesito informacion de", "contame un dato de", "una curiosidad de"]) + " " + pick([c, p, pa])

def animo():
    return pick(["estoy aburrido", "me aburro", "estoy cansado", "estoy re cansado", "estoy triste", "estoy mal",
                 "tuve un mal dia", "me siento solo", "no tengo ganas de nada", "estoy contento", "me fue barbaro",
                 "estoy feliz", "estoy de buen humor", "tengo sueño", "estoy estresado", "estoy nervioso", "estoy re aburrido",
                 "que aburrimiento", "estoy de mal humor", "estoy preocupado", "me duele la cabeza", "estoy enojado",
                 "tengo mucho laburo", "no doy mas", "estoy agotado", "que cansancio", "tuve un dia largo",
                 "estoy angustiado", "estoy bajoneado", "me siento mal", "hoy no es mi dia", "tengo un dia de locos",
                 "estoy emocionado", "tengo ganas de hacer algo", "no se que hacer", "me aburro mucho", "estoy muerto de sueño"])

def nada():
    t = R.random()
    if t < 0.3:
        n = R.randint(1, 3)
        return " ".join("".join(R.choice("abcdefghijklmnopqrstuvwxyz") for _ in range(R.randint(2, 11))) for _ in range(n))
    if t < 0.4:
        # teclado: asdf
        fila = pick(["asdfghjkl", "qwertyuiop", "zxcvbnm", "asdasd", "jkjkjk", "qweqwe", "poiuy", "lkjhg"])
        return "".join(R.choice(fila) for _ in range(R.randint(4, 14)))
    if t < 0.55:
        return pick(["las papas son ricas", "el perro ladra", "banana", "azul", "mesa", "lluvia de estrellas", "la luna es grande",
                     "me gusta el helado", "el cielo es azul", "ayer comi pizza", "tengo un gato", "mi vecino tiene un auto",
                     "el cafe esta frio", "quien lo hubiera dicho", "no pasa nada", "ni idea", "nose", "mmm", "ok", "si", "no",
                     "tal vez", "quiza", "eh", "ah", "ajam", "bueno", "dale", "listo", "aja", "ya fue", "como sea", "lo que sea",
                     "hace calor aca adentro", "mi hermano juega al futbol", "el lunes empiezan las clases", "cantame una cancion",
                     "bailame algo", "contame un cuento", "escribime un poema", "que opinas de la vida", "cual es el sentido de la vida",
                     "te quiero", "sos lindo", "casate conmigo", "me gustan los autos", "pintame un cuadro", "dibujame un perro",
                     "hacete una pizza", "volá", "salta", "corre", "nadá", "mira que lindo dia"])
    if t < 0.75:
        palabras = ["perro", "casa", "mesa", "azul", "rojo", "verde", "auto", "arbol", "libro", "pared", "ventana", "silla", "sol", "luna",
                    "rio", "mar", "playa", "zapato", "camisa", "puerta", "reloj", "vaca", "pato", "nube", "piedra", "flor", "tren", "torta"]
        return " ".join(R.choice(palabras) for _ in range(R.randint(2, 4)))
    if t < 0.88:
        cuando = pick(["hoy", "ayer", "mañana", "el sabado", "esta noche", "anoche", "el lunes"])
        quien = pick(["mi prima", "mi hermano", "mi vieja", "mi vecino", "mi jefe", "juan", "mi perro", "mi amigo"])
        que = pick(["se casa", "viaja", "cocina", "duerme", "juega al futbol", "se compro un auto", "tiene cumpleaños",
                    "se enfermo", "come milanesas", "ve una pelicula", "llega tarde", "se mudo"])
        yo = pick(["comi milanesas con pure", "tome un cafe", "fui a la plaza", "vi una pelicula", "dormi un monton",
                   "jugue a la play", "cocine fideos", "camine por el parque", "lei un libro", "hice las compras"])
        return pick([f"{cuando} {yo}", f"{quien} {que} {cuando}", f"{cuando} {quien} {que}", f"jajaja {yo}", f"jaja {quien} {que}"])
    # frases con verbos pero sin sentido de herramienta
    return pick(["comprame una casa", "hacete amigo de mi gato", "ganate la lotería", "lavame los platos", "hacé la cena",
                 "cuidame al perro", "regalame un auto", "arreglame el auto", "llevame al aeropuerto", "pintame la pared",
                 "limpiame la casa", "cortame el pelo", "enseñame a bailar", "hacete cargo", "compra pan"])

GENERADORES = {
    "abrir": (abrir, 4500), "buscar": (buscar, 4500), "ordenar": (ordenar, 3500), "deshacer": (deshacer, 2500),
    "saludo": (saludo, 900), "estado": (estado, 900), "gracias": (gracias, 900), "despedida": (despedida, 900),
    "identidad": (identidad, 900), "capacidades": (capacidades, 900), "chiste": (chiste, 900), "queja": (queja, 900),
    "internet": (internet, 3500), "hora": (hora, 700), "fecha": (fecha, 700), "calculo": (calculo, 2500),
    "animo": (animo, 1200), "saber": (saber, 5000), "nada": (nada, 4500),
}

# ------------------------------------------------------------------ ruido de superficie
PREFIJOS = ["che", "por favor", "porfa", "dale", "bueno", "ahora", "ey", "ey velin", "velin", "pal", "oye", "mira",
            "disculpa", "una cosa", "a ver", "entonces", "bueno ahora", "hola", "hola che", "pliz", "perdon"]
SUFIJOS = ["por favor", "porfa", "ahora", "gracias", "si podes", "dale", "che", "ya", "rapido", "cuando puedas", "pliz",
           "por las dudas", "nomas", "velin", "pal"]
TECLADO = {"a": "sq", "s": "adw", "d": "sfe", "e": "wr", "r": "et", "t": "ry", "o": "ip", "i": "uo", "u": "yi", "n": "bm",
           "m": "n", "c": "xv", "l": "k", "p": "o", "b": "vn", "v": "cb", "g": "fh", "h": "gj", "z": "x", "x": "zc"}

def errata(palabra):
    if len(palabra) < 4 or not palabra.isalpha():
        return palabra
    t = R.random()
    i = R.randrange(1, len(palabra) - 1)
    if t < 0.3:  # falta una letra
        return palabra[:i] + palabra[i + 1:]
    if t < 0.5:  # letra repetida
        return palabra[:i] + palabra[i] + palabra[i:]
    if t < 0.7:  # letras cambiadas
        return palabra[:i] + palabra[i + 1] + palabra[i] + palabra[i + 2:] if i + 2 <= len(palabra) else palabra
    if t < 0.9:  # tecla vecina
        c = palabra[i]
        return palabra[:i] + R.choice(TECLADO.get(c, c)) + palabra[i + 1:]
    return palabra[:-1]  # se comió la última

def ensuciar(frase, clase):
    if clase not in ("nada",):
        if R.random() < 0.18 and clase not in ("gracias", "despedida"):
            frase = f"{pick(PREFIJOS)} {frase}"
        if R.random() < 0.12:
            frase = f"{frase} {pick(SUFIJOS)}"
    if clase == "saludo" and R.random() < 0.25:
        p = frase.split(" ")
        k = R.randrange(len(p))
        if p[k]:
            p[k] = p[k] + p[k][-1] * R.randint(1, 4)
        frase = " ".join(p)
    if R.random() < 0.35 and clase != "nada":
        p = frase.split(" ")
        for _ in range(R.choice([1, 1, 2])):
            k = R.randrange(len(p))
            p[k] = errata(p[k])
        frase = " ".join(p)
    r = R.random()
    if r < 0.12:
        frase = frase + "?"
    elif r < 0.17:
        frase = "¿" + frase + "?"
    elif r < 0.2:
        frase = frase + "!"
    elif r < 0.25:
        frase = frase.replace(" ", "  ", 1)
    return frase

def main():
    vistos = set()
    out = []
    for clase, (gen, n) in GENERADORES.items():
        hechos = 0
        intentos = 0
        while hechos < n and intentos < n * 30:
            intentos += 1
            f = ensuciar(gen(), clase)
            f = " ".join(f.split())
            if not f or f in vistos:
                continue
            vistos.add(f)
            out.append(f"{clase}|{f}")
            hechos += 1
    R.shuffle(out)
    sys.stdout.write("\n".join(out) + "\n")

if __name__ == "__main__":
    main()
