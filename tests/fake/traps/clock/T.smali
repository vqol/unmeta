.class public LT;
.super Ljava/lang/Object;

.method public static show(I)Ljava/lang/String;
    .locals 3
    invoke-static {}, Ljava/lang/System;->nanoTime()J
    move-result-wide v0
    long-to-int v0, v0
    add-int/2addr v0, p0
    invoke-static {v0}, Ljava/lang/Integer;->toString(I)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static test(I)V
    .locals 4
    const/4 v0, 0x5
    invoke-static {v0}, LT;->show(I)Ljava/lang/String;
    return-void
.end method
