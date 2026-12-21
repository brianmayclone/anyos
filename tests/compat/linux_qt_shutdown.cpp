// SPDX-License-Identifier: MIT
// Build on Debian Bookworm with qtbase5-dev and qtdeclarative5-dev.
// g++ -std=c++17 -fPIC linux_qt_shutdown.cpp -o qexit $(pkg-config --cflags --libs Qt5QuickWidgets Qt5DBus Qt5Network)
#include <QtCore/QThread>
#include <QtCore/QTimer>
#include <QtDBus/QDBusConnection>
#include <QtGui/QOffscreenSurface>
#include <QtGui/QOpenGLContext>
#include <QtNetwork/QNetworkAccessManager>
#include <QtQuickWidgets/QQuickWidget>
#include <QtWidgets/QApplication>
#include <QtWidgets/QHBoxLayout>
#include <QtWidgets/QLabel>
#include <QtWidgets/QOpenGLWidget>
#include <cstdio>
#include <memory>

static void step(const char *msg) {
    std::printf("QTEXIT %s\n", msg);
    std::fflush(stdout);
}

enum Features { Bus = 1, Network = 2, GL = 4, Quick = 8, Share = 16, Worker = 32 };

static int run(int &argc, char **argv, int flags) {
    QCoreApplication::setAttribute(Qt::AA_ShareOpenGLContexts, flags & Share);
    QApplication app(argc, argv);
    if ((flags & Bus) && !QDBusConnection::sessionBus().isConnected()) return 2;
    std::unique_ptr<QNetworkAccessManager> network;
    if (flags & Network) network.reset(new QNetworkAccessManager);
    {
        std::unique_ptr<QWidget> window;
        if (flags & Quick) {
            window.reset(new QWidget);
            auto layout = new QHBoxLayout(window.get());
            for (auto color : {Qt::red, Qt::blue}) {
                auto view = new QQuickWidget(window.get());
                view->setClearColor(color);
                layout->addWidget(view);
            }
        } else if (flags & GL) {
            window.reset(new QOpenGLWidget);
        } else {
            window.reset(new QLabel("LXE Qt shutdown test"));
        }
        window->setWindowTitle("LXE Qt test");
        window->resize(480, 240);
        window->show();
        QOffscreenSurface surface;
        QThread thread;
        if (flags & Worker) {
            surface.create();
            auto gl = new QOpenGLContext;
            gl->setFormat(surface.format());
            gl->setShareContext(QOpenGLContext::globalShareContext());
            if (!surface.isValid() || !gl->shareContext() || !gl->create() ||
                !QOpenGLContext::areSharing(gl, gl->shareContext())) {
                delete gl;
                return 3;
            }
            gl->moveToThread(&thread);
            QObject::connect(&thread, &QThread::finished, gl, &QObject::deleteLater);
            thread.start();
            bool ready = false;
            QMetaObject::invokeMethod(gl, [&] {
                ready = gl->makeCurrent(&surface);
                if (ready) gl->doneCurrent();
            }, Qt::BlockingQueuedConnection);
            if (!ready) {
                thread.quit();
                thread.wait();
                return 4;
            }
            step("offscreen ready");
        }
        QTimer::singleShot(1500, window.get(), &QWidget::close);
        int result = app.exec();
        step("event loop ended");
        thread.quit();
        thread.wait();
        if (result) return result;
        if ((flags & GL) && !static_cast<QOpenGLWidget *>(window.get())->isValid()) return 5;
    }
    step("widgets destroyed");
    network.reset();
    step("leaving application scope");
    return 0;
}

int main(int argc, char **argv) {
    const struct { const char *name; int flags; } modes[] = {
        {"widget", 0}, {"bus", Bus}, {"network", Bus | Network},
        {"gl", GL | Bus | Network}, {"glshare", GL | Bus | Network | Share},
        {"quick", Quick}, {"quickshare", Quick | Share},
        {"quicknet", Quick | Share | Bus | Network},
        {"worker", Quick | Share | Bus | Network | Worker},
    };
    for (auto mode : modes) {
        if (argc != 2 || QByteArray(argv[1]) != mode.name) continue;
        int result = run(argc, argv, mode.flags);
        if (!result) step("application destroyed");
        return result;
    }
    return 1;
}
