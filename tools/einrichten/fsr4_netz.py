# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Die Laufzeit fuer FSR 4 direkt von ihren Urhebern, fuer einen Mac, auf dem kein WinMac sie schon hat.

Bei uns liegt davon nichts, hier stehen nur Namen, Orte, Groessen und Pruefsummen. Drei Quellen, alle bei GitHub:
  - das Modell (FSR 4.1.2 INT8 Lite, 27.392 Byte) aus AMDs eigener Datei im FidelityFX SDK. Geladen wird nur dieses Stueck
  - der Quelltext des Metal-Ports von seinem Autor, am Commit seiner Marke crossover-v4.8
  - die Rechenschritte als Metal-Text und die Gewichte in seiner Anordnung, einzeln aus dem ZIP derselben Ausgabe
Jede Datei hat hier ihre feste Pruefsumme. Dieselben Fassungen kennt tools/macos/fsr4/build.sh."""
import json
import shutil
import sys
from pathlib import Path

import stuecke
from laufzeit import BAU, MODELL
from stuecke import Stueck

sys.path.append(str(BAU.parent))
import wide                                                          # noqa: E402

REPO, COMMIT, MARKE = 'mfxswitch/omniscale', 'ac59c6b119623d1a5e5bdc110ba26979230fb785', 'crossover-v4.8'      # hiess frueher pikandchute/fsr4-native-macos; GitHub leitet um
QUELLE = 'https://raw.githubusercontent.com/%s/%s/' % (REPO, COMMIT)
ZIP = 'https://github.com/%s/releases/download/%s/FSR4-Mac-v4.8.zip' % (REPO, MARKE)
SDK = 'https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/7539ae8b6568ad29ed78a753404351daf3b5cca7/'      # AMD FidelityFX SDK 2.4.0, dasselbe wie redstone.py
DLL, DLL_ORT = SDK+'Kits/FidelityFX/signedbin/amd_fidelityfx_upscaler_vk.dll', 0x677d90
GEWICHTE = ('initializers-lite.bin', 27392, '4b9898da719dc2dca5dc45fd71dec5f80bdb9886a580fe3038af59efe637d55e')
# Was der Port zum Rechnen braucht: genau die Dateien, die build.sh prueft, und seine drei Lizenztexte
DATEIEN = {
    'src/fsr41x/fsr411_runtime.h': (142724, '3b5973b4ebf442d5273a77b5e7473bb71093e3cd6f5e2c4f0a5e76862b045bda'),
    'src/fsr41x/fsr412_session.inc': (18437, '99c7001a829f382be42b68ccdba2a895888615d5689677061c6c1945407148e5'),
    'src/fsr41x/shaders/fsr411_mpp.metal': (86403, '1ff6877a2a82cae4d00970f3675359bf2ec5d7d5ee26c4bce19aa003bca60fcc'),
    'src/fsr41x/shaders/fsr411_helpers.metal': (3303, 'afda6b32cd4f3f02ce7d84084e31a46b7a121c4d8191c1c979e1bc08beb3b436'),
    'src/fsr41x/fsr411_mpp_policy.h': (3468, '9238fa68bf13cc08034f25cca166aa388e6fe7085f6b298c25092093b2417b4d'),
    'src/fsr41x/fsr411_model.h': (13470, 'b9babc06275a638736485acb43f8f799de08b993be6efa502338c321c4cb0cf6'),
    'src/fsr41x/fsr412_neural_tile.h': (2482, '2e345c14d57bca459416381d08088960e6bad5139967e0384631ba8e25cfb77f'),
    'src/fsr41x/fsr41x_reduced_grid.h': (12756, '096882b52a448aefc1e988165015961bd5dbcecb3ae12bb6f3a88e47581d5719'),
    'src/fsr41x/fsr411_simd_weights.h': (7267, '867f733a9f60cf565bdda7e6edeb05c7d569bb80069b583994a5e766c0882f33'),
    'src/fsr41x/fsr411_scratch_layout.h': (1792, '771f8806e4cbfc2edeb2df0123f8448ce22692b19a159ccf9c7f89ff0adf93c7'),
    'src/common/fsr4_input.h': (13113, '486daef1dc04f9ec801279b742f20f2a20ece17c98025b588a78d6fc6097466e'),
    'src/common/fsr4_log.h': (919, '83865571ce5630f98485b5541528617fb64f2398cf4ad4e251f62ad3de689a85'),
    'src/fsr41x/shaders/fsr41x_reduced_grid.metal': (31896, '872f74cf4c056b37807478f262344980ef4508cb19633e5ef1c0470ab204bafb'),
    'src/fsr41x/shaders/fsr41x_rg_heads_mpp.metal': (3452, '07d85b5152a616bf9c8d8e7df44b15ce73c2b26cf1aa71719893f7da81c3b438'),
    'src/fsr41x/shaders/fsr411_simd.metal': (31380, 'fc5cfe7ead42348be7ad9950c6c3b3f43799667b650d0d7dd201358a1ec73286'),
}
LIZENZEN = {
    'third_party/fsr411/LICENSE': (1114, 'af61f617d758292a208c2c9e4c14a7b9058c9f96b60f7f73da965864799934c2'),
    'third_party/fsr411/LICENSE.AMD.md': (1580, 'cbb7f951235dd6e580c54619097265a69b6ef97e80f1953ca9bf52285413ac61'),
    'third_party/fsr411/NOTICE.upstream.md': (3630, '152806e164fecb55510bbd9e66f7d949aeb50530406c51731a85a8b3d89294bf'),
}
# Die Rechenschritte in build/: fuer 1080p und fuer Groessen bis 4K, mit eigener und mit fester Belichtung, dazu die Gewichte
ORDNER = ('fsr412_1080_di0_lm1_jm0_cs0_ae0_o1_up0_pc1_v5', 'fsr412_1080_di1_lm1_jm0_cs0_ae0_o1_up0_pc1_v5', 'fsr412_1080_di1_lm1_jm0_cs0_ae1_o1_up0_pc1_v5',
          'fsr412_2160_di1_lm1_jm0_cs0_ae0_o1_up0_pc1_v5', 'fsr412_2160_di1_lm1_jm0_cs0_ae1_o1_up0_pc1_v5', 'fsr412_native_1080', 'fsr412_native_2160')
# (Name, in welchen Ordnern sie so liegt, wo sie im ZIP anfaengt, dort gepackt so gross, ausgepackt so gross, SHA-256)
SCHRITTE = (
    ('fsr411_native_weights.bin', '56', 16811830, 44487, 57920, 'a814c02dace4e1fbc5b291e177e05fc2eb8c764631840512f3fd118fd396e492'),
    ('fsr411_native_params.bin', '5', 16856473, 229, 1280, '5370b007080ffd5fa42a375b23736825e40fd465f3f21a3226350fdd07fd73bc'),
    ('fsr411_native_manifest.json', '5', 16856861, 1687, 11882, '4e3a8b77e67a6b01d438ec40e397dae3ec1099467ea36f91a561508b693f8851'),
    ('post_tile.metal', '4', 19186653, 8589, 28288, '5913e909df9a31d605529d22f759f967c9ee90a08bcd64cc18fe515661f29ca4'),
    ('bindings.json', '4', 19196124, 1975, 7401, '848dd112b93d314c6c7e374b430134c85d575834ee4e3fa204eab23c92b54776'),
    ('post.metal', '4', 19200413, 8049, 27049, '49c229b73efa85bd4145bc61af6c24ecee75771d5310ce768dd7ec0a3cea2dba'),
    ('pre.metal', '4', 19213543, 4176, 18445, '2575d9cc44fa559ae4f8c2fa6debdfc7b4a6d01c9727d24f2e5473fd814bfd2f'),
    ('pre_tile.metal', '4', 19256080, 4542, 19788, '725f33f1874d3d59de70c2c9078d749b66670f516cd53a26b014f6cd0b1da347'),
    ('bindings.json', '0', 19697248, 2112, 8788, '12c71b4d622d873c50f3c6bbdd2ada752f61066739e5d16c71eb517b68909a5f'),
    ('pre.metal', '0', 19715016, 4195, 18632, '21ad412966e6013e2f7a1a897884aa4c71fe7a766166d32d41df25f57706bf59'),
    ('pre_tile.metal', '0', 19757569, 4618, 20359, 'd8008c26d18f83fa00bead432be23ad7b31ce02a70c00bc4e5bdc5273da1945c'),
    ('pre_tile_inline.metal', '0', 19794095, 4633, 20485, '4486ac652d85844da101143a554f36cac60ee708b3d5e7d376907dc53f287df0'),
    ('fsr411_native_params.bin', '6', 23855468, 234, 1280, '02333cd34b17af8d7b060209a4b0223adf0ad27bd0ac22f0e9a8823ed0be02d2'),
    ('fsr411_native_manifest.json', '6', 23855861, 1688, 11906, '26c4885a2647aa45c3273b581d3099b17b34001b15a5a8234cf0c034656ae647'),
    ('pad0.metal', '012', 26258615, 842, 3094, '691216959228f29025731775bf22f3d7e2d113214ab926e181eb6cafee7a077e'),
    ('post_tile.metal', '01', 26259631, 8694, 28787, 'bd37a8ed62eba090056b61cc68dd38034c65edb8d6c0d7f8da1fb9c2dac019c4'),
    ('prepare_color.metal', '01234', 26268503, 532, 1251, '45662364e14c487e0c8897e4c580719c3d500715434d95d41006b5193e4ed1cf'),
    ('bindings.json', '1', 26269207, 2116, 8788, 'bf8f3b49e6099efb8e1fff95503e40e9765a57efba946b3f8f9862b382359336'),
    ('pad2.metal', '012', 26271492, 899, 3398, 'd9259d7eb243f319bdbbd97e86894dd0ee460d13d8a0fec914b6f2a9085b0e68'),
    ('pad1b.metal', '012', 26272561, 904, 3412, 'f015ae68ce4dcd0c3406d21e31556fe68fb1f94afc308ab451578ce71ed26c28'),
    ('post.metal', '01', 26273634, 8151, 27548, 'e0fb215e35feb9a82da04b4bc28f0050c93f65c8159031466de13944bdacdef2'),
    ('pad3.metal', '012', 26281954, 850, 3108, 'ff0c61fddd5cee99edb570968c90dc0b6e1c5d4e29affd2423295536a56d30cd'),
    ('pad1.metal', '012', 26282973, 843, 3107, '575068582734e957fef6900b1be4132c770ac322055abef46221bb20eb3e0097'),
    ('rcas.metal', '013', 26283985, 2826, 13427, '7002713a9c41f14644fba14cc228c5b8b31f1b6172a14bdc87426e9d3970d266'),
    ('pre.metal', '1', 26286979, 4195, 18632, '6112f2e703d2e5a8deb9f49b43e6b270a1c88e8501334c49a88a4dd2cadbd08c'),
    ('pass2.metal', '012', 26314634, 14725, 55390, '902d83b8908a72c5997f5080cac39b3072dd06620d5adebf8c8646451593e33b'),
    ('pre_tile.metal', '1', 26329532, 4619, 20359, '65efcddfd77b876ede9b8acc0d1f2d7dccf6d1a884400ec8991db70bdbece882'),
    ('ae.metal', '01234', 26334318, 3399, 24042, '377cdd4008cc337a82219c7e57bf78cd0929b7b99c2571ed61aa5e22a9dbf9d0'),
    ('pass1.metal', '012', 26337887, 11568, 66127, '5fedebbc4400541a1acbf4b01044c4c485b42ca488a2353a7b2f41a09225c709'),
    ('ae_finalize.metal', '01234', 26349631, 2757, 18597, '09e5036e2e190af98de335023d9f42eec32427b059a0f06d6537a5380b19df39'),
    ('pass3.metal', '012', 26352558, 4404, 24955, '20f1c423122e1d909117f98bc81cf04e30af62a33b93ee873f71a8be00127027'),
    ('post_tile_inline.metal', '01', 26357143, 8736, 28882, '3290c407f318c45abbd4a0583652870e9cf21acd638738c554510039d0140f54'),
    ('pre_tile_inline.metal', '1', 26366059, 4634, 20485, '8858262d410a396963244d6f3eb2266e8676bfe2a7d8fc507167f0d2e0c4fd85'),
    ('post_tile.metal', '2', 29054812, 8590, 28288, '3dadc422fd0cd222b8a0aa88979bb3c9e466807b59625833fbd05ad2d3d6b771'),
    ('bindings.json', '2', 29064284, 1971, 7401, 'df05a0f115f1c5953ec30a5f5587fd2ce2ff31498223f19a3716a09cfbc8f03a'),
    ('post.metal', '2', 29068566, 8050, 27049, '82a3768555b7e65baac9442c00665d82a6ca6821e1f2f4b625d9c61dd7efedc1'),
    ('rcas.metal', '24', 29078816, 2710, 12851, 'ddef55ba40c4e85d53a2296ef81d468bfd2104739b06bd327d4c2d593a7ccdb4'),
    ('pre.metal', '2', 29081694, 4176, 18445, '93702e37392c7f098597ed922223f732284df06b9313be0e12fd43b3839d1a8d'),
    ('pre_tile.metal', '2', 29124228, 4542, 19788, 'eeea77c4a40678f72757e3d537de8a9c1bde82069491fd39ee82c8327a7ec670'),
    ('pad0.metal', '34', 32473174, 844, 3097, '25f6668ab5e9d7683b044655957cd9bc8e1c29de3ff12abdd7300cdf4ae6918d'),
    ('post_tile.metal', '3', 32474192, 8693, 28787, 'b295ada95d5bd013da08e72b43e1832f0d141247db90f8aa9a62fd30296649ee'),
    ('bindings.json', '3', 32483767, 2126, 8788, '715c5775cc2371b7a1fc2496c3f9d9a33d2528992d8ab35edb8ad1436e36a02c'),
    ('pad2.metal', '34', 32486062, 901, 3400, 'df9f5e61409f5234103e08c68d030f216135d75f40bb632c295b2a7b53e13cf7'),
    ('pad1b.metal', '34', 32487133, 905, 3414, '41e75d63a475a779a9dbeffc13375129417d66735f186b90f87f76ec9cadf335'),
    ('post.metal', '3', 32488207, 8150, 27548, 'eb42e35b6f64c20dc2a0ba63080260ed2eee4983cb23546c0f33ab2e3bfd0fb7'),
    ('pad3.metal', '34', 32496526, 851, 3111, 'b3386a121501734a2bab9abef73aa3bfff9b1cae83289362974b797485e39a6f'),
    ('pad1.metal', '34', 32497546, 845, 3111, 'c0431e0d5a48b3f4b9be213084f1c268820b4f4344953a9f59ba500491059e3b'),
    ('pre.metal', '3', 32501554, 4195, 18632, 'cf629c1020d26bfe40555d57d8bb32586042e5d1406a902f753165e674875d71'),
    ('pass2.metal', '34', 32529209, 14728, 55412, '25dc54e245b0453213afeed8c0ec97149c2feaa4de202097ffe9a8e647d2016c'),
    ('pre_tile.metal', '3', 32544110, 4619, 20359, 'c6be582da45a01aaae1191d44b3a5d1e19d7c998cea1f348f892bab7e1b91aec'),
    ('pass1.metal', '34', 32552465, 11574, 66140, '3c02422721cc3670ae242acd6cfa694b44e1e2d380df8fd9f8e98758710934b1'),
    ('pass3.metal', '34', 32567142, 4407, 24981, '15d78c288c270fa13ee5a97490b26695e1c1f7ee317dfabf145f8e94fc6a50b7'),
    ('post_tile_inline.metal', '3', 32571730, 8736, 28882, '0aa6b25a894854e278b7bc4c8523a969a18501324529dfce525cfa695947346d'),
    ('pre_tile_inline.metal', '3', 32580646, 4634, 20485, '9c1e38e21fa067a7cbe0696166aa713f20f62319e25292a38b0cc2e00099dd61'),
)


def _modell():
    name, byte, s = GEWICHTE
    return Stueck("AMD's FSR 4 model", s, byte, DLL, DLL_ORT, byte)


def alle():
    """Jedes Stueck, das geladen wird"""
    return [_modell(), *(Stueck(Path(n).name, s, byte, QUELLE+n) for n, (byte, s) in (*DATEIEN.items(), *LIZENZEN.items())),
            *(Stueck(n, s, byte, ZIP, von, gepackt, True) for n, _, von, gepackt, byte, s in SCHRITTE)]


def holen(vorrat, ziel, sag=lambda text: None):
    """Laedt alles und legt es so nach `ziel`, wie der Port es ablegt. Rueckgabe: geladene Byte"""
    n = stuecke.holen(alle(), vorrat, sag)
    stellen(vorrat, ziel, sag)
    return n


def stellen(vorrat, ziel, sag=lambda text: None):
    """Der Ordner der Laufzeit aus den Stuecken im Vorrat. Die Beschreibungen der Rechenschritte nennen das Modell mit festem Ort. Zuletzt macht wide.py die zwei
    schnelleren Schritte dazu, die in der Ausgabe fuer dieses Spiel fehlen. Geht das nicht, rechnet FSR 4 so, wie es kam."""
    ziel, da = Path(ziel), {s.sha256: s for s in alle()}
    shutil.rmtree(ziel, ignore_errors=True)
    modell = ziel/'build'/MODELL/GEWICHTE[0]

    def dazu(name, s):
        d = stuecke.lesen(vorrat, da[s])
        if name.name == 'bindings.json':
            d = (json.dumps(dict(json.loads(d), initializer=str(modell), initializer_sha256=GEWICHTE[2]), indent=2, sort_keys=True)+'\n').encode()
        name.parent.mkdir(parents=True, exist_ok=True)
        name.write_bytes(d)
    dazu(modell, GEWICHTE[2])
    for n, (_, s) in DATEIEN.items():
        dazu(ziel/n, s)
    for n, (_, s) in LIZENZEN.items():
        dazu(ziel/'src/licenses'/Path(n).name, s)                     # unter src kommen sie mit, wenn jemand den Ordner weitergibt
    for n, wo, _, _, _, s in SCHRITTE:
        for x in wo:
            dazu(ziel/'build'/ORDNER[int(x)]/n, s)
    if not wide.make(ziel):
        sag('The two faster steps of FSR 4 could not be made. It computes the way its author published it, a little slower.')
    return ziel
